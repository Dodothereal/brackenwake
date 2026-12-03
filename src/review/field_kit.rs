mod gathering;

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use macroquad::prelude::*;

use super::{Encoder, FPS, Result, aim, center, view_turn};
use crate::art::Atlas;
use crate::equipment::ToolKind;
use crate::inventory::{
    BELT, CraftAvailability, Inventory, RECIPES, Recipe, SLOTS, SpreadMode, Stack,
};
use crate::player::Movement;
use crate::session::{Expedition, Terrain};
use crate::workshop::{FIRINGS, Slot};
use crate::world::{self, Block, Pos, Realm};
use crate::{Live, Panel, SIM_HZ, SIM_STEP};

use Block::*;

const FINISHES: [Block; 5] = [ReedMat, RiftPaver, ChalkMosaic, MarbledBrick, CopperFacet];
const SPADE_USES: u16 = 6; // The starter dirt, four clay and one sand.

type Totals = [i32; Block::ALL.len()];

pub async fn record(
    live: &mut Live,
    atlas: &Atlas,
    dir: &Path,
    encoder: Option<&Path>,
) -> Result<()> {
    let starter = Inventory::starter();
    require(
        live.game.terrain.realm == Realm::Lowlands
            && live.game.inventory.slots == starter.slots
            && live.game.inventory.cursor.is_none()
            && RECIPES
                .iter()
                .all(|recipe| !live.game.inventory.pinned(recipe))
            && ToolKind::ALL
                .into_iter()
                .all(|kind| live.game.equipment.durability(kind).is_none()),
        "Field Kit capture requires a fresh Lowlands expedition",
    )?;

    let (plot, approach) = find_plot(&mut live.game)?;
    let mut film = Film::new(dir, encoder, plot)?;
    crate::ui::set_field_kit_review_view(false);
    live.prime_view(atlas);
    starter_outpost(&mut film, live, atlas, &approach).await?;
    gathering::record(&mut film, live, atlas).await?;
    workshop(&mut film, live, atlas).await?;
    finish_outpost(&mut film, live, atlas).await?;
    film.finish()
}

#[derive(Clone, Copy)]
struct Plot(Pos);

impl Plot {
    fn at(self, x: i32, y: i32, z: i32) -> Pos {
        [self.0[0] + x, self.0[1] + y, self.0[2] + z]
    }

    fn stance(self) -> Pos {
        self.at(0, 0, -2)
    }

    fn cache(self) -> Pos {
        self.at(2, 0, 0)
    }

    fn trestle(self) -> Pos {
        self.at(-2, 0, 0)
    }

    fn kiln(self) -> Pos {
        self.at(3, 0, -1)
    }

    fn waypost(self) -> Pos {
        self.at(-3, 0, -3)
    }
}

struct Film {
    dir: PathBuf,
    trace: BufWriter<File>,
    encoder: Option<Encoder>,
    plot: Plot,
    placed: Vec<(Pos, Block)>,
    dug: Vec<(Realm, Pos)>,
    camp_wayposts: Vec<(Realm, Pos)>,
    outpost_while_away: Totals,
    frame: usize,
    step: usize,
    chapter: &'static str,
    caption: String,
    panel: Option<Panel>,
}

impl Film {
    fn new(dir: &Path, encoder: Option<&Path>, plot: Plot) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let mut trace = BufWriter::new(File::create(dir.join("field-kit-route.csv"))?);
        writeln!(
            trace,
            "frame,time_s,seed,realm,chapter,operation,panel,x,y,z,detail,stock_delta,step_png"
        )?;
        let encoder = encoder
            .map(|path| Encoder::new(path, &dir.join("field-kit.mp4")))
            .transpose()?;
        Ok(Self {
            dir: dir.into(),
            trace,
            encoder,
            plot,
            placed: Vec::new(),
            dug: Vec::new(),
            camp_wayposts: Vec::new(),
            outpost_while_away: [0; Block::ALL.len()],
            frame: 0,
            step: 0,
            chapter: "starter expedition",
            caption: String::new(),
            panel: None,
        })
    }

    fn now(&self) -> f32 {
        self.frame as f32 / FPS as f32
    }

    fn row(
        &mut self,
        live: &Live,
        action: &str,
        at: Option<Pos>,
        detail: &str,
        delta: &[(Block, i32)],
        png: &str,
    ) -> Result<()> {
        let [x, y, z] = at.map_or_else(
            || live.game.player.position.to_array(),
            |pos| pos.map(|n| n as f32),
        );
        let panel = match self.panel {
            None => "world",
            Some(Panel::FieldKit) => "field kit",
            Some(Panel::Cache(_)) => "cache",
            Some(Panel::Trestle(_)) => "trestle",
            Some(Panel::Machine(_, _)) => "kiln",
        };
        let delta = delta
            .iter()
            .map(|(block, count)| format!("{}={count:+}", block.name()))
            .collect::<Vec<_>>()
            .join(" | ");
        writeln!(
            self.trace,
            "{},{:.2},{},{},{},{},{},{x:.3},{y:.3},{z:.3},{},{},{}",
            self.frame,
            self.now(),
            live.game.terrain.seed,
            live.game.terrain.realm.name(),
            csv(self.chapter),
            csv(action),
            csv(panel),
            csv(detail),
            csv(&delta),
            csv(png),
        )?;
        self.trace.flush()?;
        Ok(())
    }

    fn stock(&self, game: &mut Expedition) -> Totals {
        let mut total = if game.terrain.realm == Realm::Lowlands {
            self.outpost_stock(game)
        } else {
            self.outpost_while_away
        };
        for stack in game
            .inventory
            .slots
            .into_iter()
            .flatten()
            .chain(game.inventory.cursor)
        {
            total[stack.block as usize] += i32::from(stack.count);
        }
        total
    }

    fn outpost_stock(&self, game: &mut Expedition) -> Totals {
        let mut total = [0; Block::ALL.len()];
        let mut add = |stack: Stack| total[stack.block as usize] += i32::from(stack.count);
        if let Some((cache, _)) = game.cache_inventory(self.plot.cache()) {
            for stack in cache.slots.into_iter().flatten() {
                add(stack);
            }
        }
        if let Some((kiln, _)) = game.machine_inventory(self.plot.kiln()) {
            for stack in [Slot::Feed, Slot::Fuel, Slot::Output]
                .into_iter()
                .filter_map(|slot| kiln.stack(slot))
            {
                add(stack);
            }
        }
        for &(pos, block) in &self.placed {
            if game.terrain.sample(pos) == block {
                add(Stack { block, count: 1 });
            }
        }
        total
    }

    fn receipt(
        &mut self,
        live: &mut Live,
        before: Totals,
        action: &str,
        at: Option<Pos>,
        detail: &str,
        delta: &[(Block, i32)],
    ) -> Result<()> {
        let mut expected = before;
        for &(block, count) in delta {
            expected[block as usize] += count;
        }
        let actual = self.stock(&mut live.game);
        for block in Block::ALL {
            require(
                expected[block as usize] == actual[block as usize],
                format!(
                    "{action}: {} balance expected {}, got {}",
                    block.name(),
                    expected[block as usize],
                    actual[block as usize],
                ),
            )?;
        }
        self.row(live, action, at, detail, delta, "")
    }

    fn open(&mut self, live: &mut Live, panel: Panel) -> Result<()> {
        let pos = match panel {
            Panel::FieldKit => None,
            Panel::Cache(pos) | Panel::Trestle(pos) | Panel::Machine(pos, _) => Some(pos),
        };
        if let Some(pos) = pos {
            aim(live, center(pos));
            require(
                live.inspect() == Some(panel),
                format!("fixture at {pos:?} is out of sight"),
            )?;
        }
        self.panel = Some(panel);
        self.row(
            live,
            "open panel",
            pos,
            "Programmatic route / native panel state",
            &[],
            "",
        )
    }

    async fn draw(
        &mut self,
        live: &mut Live,
        atlas: &Atlas,
        movement: Movement,
        png: Option<&str>,
    ) -> Result<()> {
        let now = self.now();
        for _ in 0..SIM_HZ / FPS as u64 {
            live.tick(movement, SIM_STEP, now);
        }
        live.stream(atlas, 2);
        // No pressed application inputs should drive the UI during the route.
        clear_input_queue();
        crate::stock_ui::activate(self.panel);
        let kit = self.panel == Some(Panel::FieldKit);
        live.draw(atlas, now, self.panel.is_none(), false, kit);
        if let Some(panel) = self.panel {
            live.draw_fixture(atlas, panel, now);
        }
        if !self.caption.is_empty() {
            let width = measure_text(&self.caption, None, 21, 1.0).width + 34.0;
            let x = (screen_width() - width) * 0.5;
            draw_rectangle(x, 15.0, width, 34.0, color_u8!(12, 27, 21, 240));
            draw_rectangle(x, 15.0, 3.0, 34.0, color_u8!(137, 207, 179, 255));
            draw_text(
                &self.caption,
                x + 17.0,
                38.0,
                21.0,
                color_u8!(247, 235, 206, 255),
            );
        }
        if png.is_some() || self.encoder.is_some() {
            let image = get_screen_data();
            if let Some(png) = png {
                let path = self.dir.join(png);
                image.export_png(path.to_str().ok_or("step PNG path is not UTF-8")?);
            }
            if let Some(encoder) = &mut self.encoder {
                encoder.frame(&image)?;
            }
        }
        self.frame += 1;
        next_frame().await;
        Ok(())
    }

    async fn shot(
        &mut self,
        live: &mut Live,
        atlas: &Atlas,
        name: &str,
        caption: &str,
        frames: usize,
    ) -> Result<()> {
        self.step += 1;
        self.caption = caption.into();
        let png = format!("{:02}-{name}.png", self.step);
        // Let edited geometry and the fixture panels settle for the step still.
        for index in 0..frames {
            if index == frames.min(5) - 1 {
                self.row(live, "step PNG", None, caption, &[], &png)?;
                self.draw(live, atlas, Movement::default(), Some(&png))
                    .await?;
            } else {
                self.draw(live, atlas, Movement::default(), None).await?;
            }
        }
        Ok(())
    }

    async fn turn_from(&mut self, live: &mut Live, atlas: &Atlas, previous: Vec2) -> Result<()> {
        let target = vec2(live.game.player.yaw, live.game.player.pitch);
        for angle in view_turn(previous, target) {
            live.game.player.yaw = angle.x;
            live.game.player.pitch = angle.y;
            self.draw(live, atlas, Movement::default(), None).await?;
        }
        live.game.player.yaw = target.x;
        live.game.player.pitch = target.y;
        Ok(())
    }

    async fn walk(
        &mut self,
        live: &mut Live,
        atlas: &Atlas,
        route: &[Pos],
        caption: &str,
    ) -> Result<()> {
        self.panel = None;
        self.caption = caption.into();
        for &pos in route {
            let desired = feet(pos);
            let mut arrived = false;
            for _ in 0..34 {
                let player = &mut live.game.player;
                let offset = desired - player.position;
                let flat = offset.xz();
                if flat.length() < 0.13 && offset.y.abs() < 0.18 {
                    arrived = true;
                    break;
                }
                if flat.length_squared() > 0.015 {
                    let yaw = flat.x.atan2(flat.y);
                    let difference = (yaw - player.yaw + std::f32::consts::PI)
                        .rem_euclid(std::f32::consts::TAU)
                        - std::f32::consts::PI;
                    player.yaw += difference.clamp(-0.25, 0.25);
                }
                player.pitch += (-0.12 - player.pitch) * 0.22;
                let (sine, cosine) = player.yaw.sin_cos();
                let travel = (flat * 5.0).clamp_length_max(1.0);
                let movement = Movement {
                    forward: travel.dot(vec2(sine, cosine)),
                    right: travel.dot(vec2(-cosine, sine)),
                    jump: player.grounded && offset.y > 0.38,
                    ..Movement::default()
                };
                self.draw(live, atlas, movement, None).await?;
            }
            require(
                arrived,
                format!("walk to {pos:?} stopped at {:?}", live.game.player.position),
            )?;
        }
        self.row(live, "walk", None, caption, &[], "")
    }

    async fn place(&mut self, live: &mut Live, atlas: &Atlas, at: Pos, block: Block) -> Result<()> {
        require(
            live.game.terrain.realm == Realm::Lowlands,
            "Field Kit replay construction belongs to the Lowlands outpost",
        )?;
        self.panel = None;
        let before = self.stock(&mut live.game);
        let kit = &mut live.game.inventory;
        let source = pocket(kit, block)?;
        if source >= BELT {
            kit.swap_with_belt(source, BELT - 1);
        }
        kit.selected = source.min(BELT - 1);
        require(
            live.game.terrain.sample(at) == Air,
            format!("placement {at:?} is occupied"),
        )?;
        // Aim just inside the supporting face. A shallow view can hit the near face
        // of a plinth first, so try its near and far edges as well.
        let previous = vec2(live.game.player.yaw, live.game.player.pitch);
        let support = center(at) - Vec3::Y * 0.51;
        let aimed = [
            Vec2::ZERO,
            vec2(0.0, -0.36),
            vec2(0.0, 0.36),
            vec2(-0.36, 0.0),
            vec2(0.36, 0.0),
        ]
        .into_iter()
        .any(|offset| {
            aim(live, support + vec3(offset.x, 0.0, offset.y));
            live.hit().is_some_and(|hit| hit.adjacent == at)
        });
        require(
            aimed,
            format!("no visible placement face for {} at {at:?}", block.name()),
        )?;
        self.turn_from(live, atlas, previous).await?;
        for _ in 0..3 {
            self.draw(live, atlas, Movement::default(), None).await?;
        }
        require(
            live.hit().is_some_and(|hit| hit.adjacent == at)
                && live.interact(true, self.now()) == Some(block)
                && live.game.terrain.sample(at) == block,
            format!("raycast placement of {} at {at:?} failed", block.name()),
        )?;
        self.placed.push((at, block));
        self.receipt(live, before, "place from belt", Some(at), block.name(), &[])
    }

    async fn harvest(
        &mut self,
        live: &mut Live,
        atlas: &Atlas,
        at: Pos,
        block: Block,
    ) -> Result<()> {
        self.panel = None;
        let before = self.stock(&mut live.game);
        let realm = live.game.terrain.realm;
        let existing = (realm == Realm::Lowlands)
            .then(|| {
                self.placed
                    .iter()
                    .position(|&(pos, item)| pos == at && item == block)
            })
            .flatten();
        let previous = vec2(live.game.player.yaw, live.game.player.pitch);
        aim(live, center(at) + Vec3::Y * 0.40);
        require(
            live.hit().is_some_and(|hit| hit.block == at) && live.game.terrain.sample(at) == block,
            format!("{} at {at:?} is out of sight", block.name()),
        )?;
        self.turn_from(live, atlas, previous).await?;
        let frame_time = 1.0 / FPS as f32;
        let max_frames =
            (live.game.equipment.seconds_to_collect(block) / frame_time).ceil() as usize + 2;
        for _ in 0..max_frames {
            require(
                live.hit().is_some_and(|hit| hit.block == at),
                format!("lost sight of {} at {at:?} during timed work", block.name()),
            )?;
            let collected = live.work(frame_time, self.now());
            self.draw(live, atlas, Movement::default(), None).await?;
            if collected == Some(block) {
                require(
                    live.game.terrain.sample(at) == Air,
                    "completed work did not clear the voxel",
                )?;
                if let Some(index) = existing {
                    self.placed.remove(index);
                    return self.receipt(
                        live,
                        before,
                        "recover placed sample",
                        Some(at),
                        block.name(),
                        &[],
                    );
                }
                self.dug.push((realm, at));
                return self.receipt(
                    live,
                    before,
                    "harvest terrain",
                    Some(at),
                    block.name(),
                    &[(block, 1)],
                );
            }
        }
        Err(format!("timed work did not collect {} at {at:?}", block.name()).into())
    }

    fn craft(&mut self, live: &mut Live, block: Block, batches: u16, maximum: bool) -> Result<()> {
        let recipe = recipe(block)?;
        let count = recipe.output.count * batches;
        let before = self.stock(&mut live.game);
        let kit = &mut live.game.inventory;
        require(
            kit.craft_availability(recipe) == CraftAvailability::Ready,
            format!("{} is unavailable", recipe.name),
        )?;
        let output = if maximum {
            kit.craft_maximum(recipe)
        } else {
            kit.craft_quantity(recipe, batches)
        };
        require(
            output == Some(count),
            format!("{} did not produce {count}", recipe.name),
        )?;
        let mut delta = cost(recipe.inputs, batches);
        delta.push((block, i32::from(count)));
        let action = if maximum {
            "craft maximum"
        } else {
            "craft quantity"
        };
        self.receipt(
            live,
            before,
            action,
            None,
            &format!("{} / {batches} batches / {count} output", recipe.name),
            &delta,
        )
    }

    fn fit(&mut self, live: &mut Live, tool: ToolKind) -> Result<()> {
        let before = self.stock(&mut live.game);
        require(
            live.game.forge(tool) && live.game.equipment.equipped() == Some((tool, tool.maximum())),
            format!("fitting {} failed", tool.name()),
        )?;
        self.receipt(
            live,
            before,
            "fit tool",
            Some(self.plot.trestle()),
            tool.name(),
            &cost(tool.cost(), 1),
        )
    }

    fn checkpoint(&mut self, live: &mut Live, name: &str) -> Result<Expedition> {
        let path = self.dir.join(name);
        let expected = self.stock(&mut live.game);
        let kit = serde_json::to_value(&live.game.inventory)?;
        let rack = serde_json::to_value(&live.game.equipment)?;
        let bin = live
            .game
            .cache_inventory(self.plot.cache())
            .ok_or("save cache missing")?
            .0
            .slots;
        let kiln = live
            .game
            .machine_inventory(self.plot.kiln())
            .map(|(m, _)| serde_json::to_value(m))
            .transpose()?;
        live.game.save(&path)?;
        self.row(live, "save checkpoint", None, name, &[], "")?;

        let mut restored = Expedition::load(&path)?;
        let actual_kiln = restored
            .machine_inventory(self.plot.kiln())
            .map(|(m, _)| serde_json::to_value(m))
            .transpose()?;
        require(
            restored.terrain.seed == live.game.terrain.seed
                && restored.terrain.realm == live.game.terrain.realm
                && restored.player.position == live.game.player.position
                && restored.player.yaw == live.game.player.yaw
                && restored.player.pitch == live.game.player.pitch
                && serde_json::to_value(&restored.inventory)? == kit
                && serde_json::to_value(&restored.equipment)? == rack
                && restored
                    .cache_inventory(self.plot.cache())
                    .ok_or("reopened cache missing")?
                    .0
                    .slots
                    == bin
                && actual_kiln == kiln
                && self.stock(&mut restored) == expected,
            format!(
                "{name}: restored position, pin, cursor, tool rack, cache, kiln or world differs"
            ),
        )?;
        self.verify_world(live, &mut restored, name)?;
        self.row(live, "verify checkpoint reload", None, name, &[], "")?;
        Ok(restored)
    }

    fn verify_world(&mut self, live: &Live, restored: &mut Expedition, name: &str) -> Result<()> {
        let terrain = &mut restored.terrain;
        let original_realm = terrain.realm;
        for realm in Realm::ALL {
            let placed = self
                .placed
                .iter()
                .copied()
                .filter(|_| realm == Realm::Lowlands);
            let dug = self
                .dug
                .iter()
                .filter(|&&(source, _)| source == realm)
                .map(|&(_, pos)| (pos, Air));
            let markers = self
                .camp_wayposts
                .iter()
                .filter(|&&(source, _)| source == realm)
                .map(|&(_, pos)| (pos, Anchor));
            let mut edits = placed.chain(dug).chain(markers).peekable();
            if edits.peek().is_none() {
                continue;
            }
            if terrain.realm != realm {
                terrain.enter(realm);
            }
            let mut count = 0;
            for (pos, block) in edits {
                // Load the underlying voxel too, so missing harvest edits cannot appear as Air.
                terrain.prepare(world::region_at(pos));
                require(
                    terrain.sample(pos) == block,
                    format!(
                        "{name}: {} {pos:?} should be {}",
                        realm.name(),
                        block.name()
                    ),
                )?;
                count += 1;
            }
            self.row(
                live,
                "verify reopened terrain",
                None,
                &format!("{name} / {} / {count} edits", realm.name()),
                &[],
                "",
            )?;
        }
        if terrain.realm != original_realm {
            terrain.enter(original_realm);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.trace.flush()?;
        if let Some(encoder) = self.encoder.take() {
            encoder.finish()?;
        }
        println!(
            "Recorded Field Kit at {FPS} fps / {} frames / {:.2} s / {}",
            self.frame,
            self.now(),
            self.dir.display()
        );
        Ok(())
    }
}

async fn starter_outpost(
    film: &mut Film,
    live: &mut Live,
    atlas: &Atlas,
    approach: &[Pos],
) -> Result<()> {
    let plot = film.plot;
    let slate = recipe(Slate)?;
    film.open(live, Panel::FieldKit)?;
    film.shot(
        live,
        atlas,
        "starter-kit",
        "Brackenwake / the starter Field Kit",
        39,
    )
    .await?;
    live.game.inventory.toggle_pin(slate);
    require(
        live.game.inventory.pinned(slate),
        "Cut slate pin did not stick",
    )?;
    film.row(live, "pin recipe", None, slate.id, &[], "")?;
    film.shot(
        live,
        atlas,
        "catalog-pin",
        "Pin Cut slate in the Field Kit catalog",
        32,
    )
    .await?;
    film.craft(live, Slate, 2, false)?;
    film.craft(live, Trestle, 1, false)?;
    film.craft(live, Cache, 1, false)?;
    film.shot(
        live,
        atlas,
        "starter-crafts",
        "Starter receipts / four slate, a trestle and a cache",
        33,
    )
    .await?;

    film.walk(
        live,
        atlas,
        approach,
        "Walk from camp to the outpost clearing",
    )
    .await?;
    film.place(live, atlas, plot.at(-3, 0, 2), Lamp).await?;
    film.place(live, atlas, plot.at(3, 0, 2), Lamp).await?;
    film.place(live, atlas, plot.trestle(), Trestle).await?;
    film.place(live, atlas, plot.cache(), Cache).await?;
    aim(live, center(plot.at(0, 0, 1)));
    film.shot(
        live,
        atlas,
        "starter-outpost",
        "Outpost raised from starter supplies",
        33,
    )
    .await?;

    film.open(live, Panel::FieldKit)?;
    let before = film.stock(&mut live.game);
    let kit = &mut live.game.inventory;
    let source = pocket(kit, Boards)?;
    require(
        kit.slots[source] == stack(Boards, 5),
        "starter board remainder should be five",
    )?;
    require(
        kit.slots[4].is_none() && kit.slots[BELT].is_none(),
        "stock demonstration pockets are occupied",
    )?;
    kit.click(source, true);
    require(
        kit.cursor == stack(Boards, 3) && kit.slots[source] == stack(Boards, 2),
        "split did not take three of five",
    )?;
    film.receipt(
        live,
        before,
        "split",
        None,
        "Belt boards 5 → 2; 3 picked up",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "split-starter-stock",
        "Split five boards / carry three",
        26,
    )
    .await?;
    let kit = &mut live.game.inventory;
    kit.spread([4, BELT], SpreadMode::OnePerPocket);
    require(
        kit.slots[4] == stack(Boards, 1)
            && kit.slots[BELT] == stack(Boards, 1)
            && kit.cursor == stack(Boards, 1),
        "one-per-pocket spread did not retain the odd board",
    )?;
    film.receipt(
        live,
        before,
        "kit spread",
        None,
        "Belt 5 +1; pack A1 +1; held 1",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "belt-and-pack",
        "One per pocket / belt, pack and one still held",
        27,
    )
    .await?;

    film.open(live, Panel::Cache(plot.cache()))?;
    let stone = pocket(&live.game.inventory, Stone)?;
    let (cache, kit) = live
        .game
        .cache_inventory(plot.cache())
        .ok_or("starter cache missing")?;
    let untouched = kit.slots[stone];
    cache.click(kit, 0, false);
    kit.click(4, false);
    cache.collect_held(kit, true);
    require(
        kit.cursor == stack(Boards, 5) && cache.slots[0].is_none() && kit.owned(Boards) == 0,
        "cache-first gather did not reunite five boards",
    )?;
    film.receipt(
        live,
        before,
        "cache gather",
        Some(plot.cache()),
        "Gathered all 5 boards from cache and kit",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "cache-gather",
        "Gather across the cache and Field Kit / five boards held",
        27,
    )
    .await?;
    let (cache, kit) = live
        .game
        .cache_inventory(plot.cache())
        .ok_or("starter cache missing")?;
    cache.spread(kit, [4, BELT, stone, SLOTS, 4], SpreadMode::Evenly);
    require(
        kit.cursor.is_none()
            && kit.slots[4] == stack(Boards, 2)
            && kit.slots[BELT] == stack(Boards, 2)
            && cache.slots[0] == stack(Boards, 1)
            && kit.slots[stone] == untouched,
        "cache spread should give 2/2/1 and skip duplicate and incompatible targets",
    )?;
    film.receipt(
        live,
        before,
        "cache spread",
        Some(plot.cache()),
        "Even spread 2 belt / 2 pack / 1 cache; skipped Stone and repeated pocket",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "belt-pack-cache",
        "Spread evenly / two on belt, two in pack, one in cache",
        33,
    )
    .await?;
    let (cache, kit) = live
        .game
        .cache_inventory(plot.cache())
        .ok_or("starter cache missing")?;
    cache.swap_with_belt(kit, 0, 4);
    require(
        kit.slots[4] == stack(Boards, 1) && cache.slots[0] == stack(Boards, 2),
        "cache belt swap failed",
    )?;
    film.receipt(
        live,
        before,
        "cache belt swap",
        Some(plot.cache()),
        "Belt pocket 5 ↔ cache A1; now 1 ↔ 2 boards",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "cache-belt-swap",
        "Belt shortcut / swap pocket 5 with cache A1",
        27,
    )
    .await?;

    film.open(live, Panel::Trestle(plot.trestle()))?;
    film.fit(live, ToolKind::SiltSpade)?;
    film.shot(
        live,
        atlas,
        "fit-spade",
        "Fit the Silt Spade with starter boards and slate",
        35,
    )
    .await?;
    film.caption = "Timed harvest / open the sod and collect dirt".into();
    film.harvest(live, atlas, plot.at(-1, -1, -1), Grass)
        .await?;
    film.harvest(live, atlas, plot.at(-1, -2, -1), Dirt).await?;
    require(
        worn(live, ToolKind::SiltSpade),
        "spade did not earn exactly one use",
    )?;
    film.open(live, Panel::Trestle(plot.trestle()))?;
    film.shot(
        live,
        atlas,
        "spade-wear",
        "Harvested dirt / the Silt Spade has 55 uses left",
        30,
    )
    .await?;
    film.checkpoint(live, "starter-outpost.json")?;
    Ok(())
}

async fn workshop(film: &mut Film, live: &mut Live, atlas: &Atlas) -> Result<()> {
    let plot = film.plot;
    film.chapter = "workshop receipts";
    film.open(live, Panel::FieldKit)?;
    film.craft(live, Slate, 1, false)?;
    film.craft(live, Lamp, 1, false)?;
    film.craft(live, Brick, 1, false)?;
    film.craft(live, Kiln, 1, false)?;
    film.place(live, atlas, plot.kiln(), Kiln).await?;
    film.open(live, Panel::Machine(plot.kiln(), Kiln))?;

    let before = film.stock(&mut live.game);
    let source = pocket(&live.game.inventory, Boards)?;
    let (kiln, kit) = live
        .game
        .machine_inventory(plot.kiln())
        .ok_or("new kiln missing")?;
    let to_pack = empty_pack(kit)?;
    let source_count = kit.slots[source].ok_or("board fuel source missing")?.count;
    kit.click(source, true);
    let held = kit.cursor;
    kiln.spread(kit, [Slot::Output.pocket()], SpreadMode::Evenly);
    require(
        kit.cursor == held && kiln.empty(),
        "kiln accepted a board deposit in its outlet",
    )?;
    film.receipt(
        live,
        before,
        "reject outlet deposit",
        Some(plot.kiln()),
        "Fuel boards stay held; the output pocket is read-only for deposits",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "kiln-rejects-fuel-deposit",
        "Kiln outlet rejects the held fuel boards",
        29,
    )
    .await?;

    let (kiln, kit) = live
        .game
        .machine_inventory(plot.kiln())
        .ok_or("new kiln missing")?;
    kiln.spread(
        kit,
        [
            Slot::Feed.pocket(),
            Slot::Fuel.pocket(),
            to_pack,
            Slot::Output.pocket(),
            Slot::Fuel.pocket(),
        ],
        SpreadMode::OnePerPocket,
    );
    require(
        kiln.stack(Slot::Fuel) == stack(Boards, 1)
            && kiln.stack(Slot::Feed).is_none()
            && kiln.stack(Slot::Output).is_none()
            && kit.slots[to_pack] == stack(Boards, 1),
        "one-per-pocket spread did not respect kiln filters",
    )?;
    for _ in 0..2 {
        kiln.spread(kit, [Slot::Fuel.pocket()], SpreadMode::OnePerPocket);
    }
    kit.click(source, false);
    require(
        kiln.stack(Slot::Fuel) == stack(Boards, 3)
            && kit.cursor.is_none()
            && kit.slots[source] == stack(Boards, source_count - 4),
        "kiln fuel receipts did not account for all four distributed boards",
    )?;
    film.receipt(
        live,
        before,
        "kiln spread fuel",
        Some(plot.kiln()),
        "Three boards to Fuel, one to pack; Feed, Output and a duplicate visit skipped",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "kiln-fuel-and-pack",
        "Same stock gesture / one board to pack, three to kiln fuel",
        36,
    )
    .await?;

    fire(film, live, atlas, Clay).await?;
    let before = film.stock(&mut live.game);
    let (kiln, kit) = live
        .game
        .machine_inventory(plot.kiln())
        .ok_or("kiln missing")?;
    kiln.take_to_kit(Slot::Output, kit);
    require(
        kiln.stack(Slot::Output).is_none() && kit.owned(Brick) == 4,
        "brick output did not transfer",
    )?;
    film.receipt(
        live,
        before,
        "receive kiln product",
        Some(plot.kiln()),
        "Two fired bricks transferred to Field Kit",
        &[],
    )?;

    fire(film, live, atlas, Sand).await?;
    let before = film.stock(&mut live.game);
    let (kiln, kit) = live
        .game
        .machine_inventory(plot.kiln())
        .ok_or("kiln missing")?;
    kiln.click(Slot::Output, kit, true);
    require(
        kit.cursor == stack(Glaze, 1) && kiln.stack(Slot::Output) == stack(Glaze, 1),
        "output split must yield one glaze and leave one",
    )?;
    kiln.click(Slot::Output, kit, false);
    kiln.spread(kit, [Slot::Output.pocket()], SpreadMode::Evenly);
    require(
        kit.cursor == stack(Glaze, 1) && kiln.stack(Slot::Output) == stack(Glaze, 1),
        "kiln accepted same-material deposit into its outlet",
    )?;
    film.receipt(
        live,
        before,
        "reject matching outlet deposit",
        Some(plot.kiln()),
        "Blue Glaze stays 1 held / 1 in output after click and spread deposits",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "kiln-rejects-matching-deposit",
        "Output is take-only / held glaze cannot be put back",
        34,
    )
    .await?;

    let (kiln, kit) = live
        .game
        .machine_inventory(plot.kiln())
        .ok_or("kiln missing")?;
    kiln.collect_held(kit, true);
    require(
        kit.cursor == stack(Glaze, 2) && kiln.stack(Slot::Output).is_none(),
        "could not gather both valid kiln products",
    )?;
    film.receipt(
        live,
        before,
        "gather kiln product",
        Some(plot.kiln()),
        "Collected 2 Blue Glaze in cursor from the kiln outlet",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "kiln-product-received",
        "Receive both fired glaze tiles from the output",
        32,
    )
    .await?;
    let (kiln, kit) = live
        .game
        .machine_inventory(plot.kiln())
        .ok_or("kiln missing")?;
    require(
        kiln.stack(Slot::Output).is_none(),
        "glaze output still occupied",
    )?;
    kit.click(empty_pack(kit)?, false);

    fire(film, live, atlas, Basalt).await?;
    let before = film.stock(&mut live.game);
    let (kiln, kit) = live
        .game
        .machine_inventory(plot.kiln())
        .ok_or("kiln missing")?;
    kiln.take_to_kit(Slot::Output, kit);
    require(
        kiln.empty() && kit.owned(CinderBrick) == 2,
        "cinder brick output did not transfer from an otherwise empty kiln",
    )?;
    film.receipt(
        live,
        before,
        "receive kiln product",
        Some(plot.kiln()),
        "Two Cinder Bricks transferred; kiln buffers empty",
        &[],
    )?;

    film.open(live, Panel::Trestle(plot.trestle()))?;
    film.fit(live, ToolKind::KilnChisel)?;
    let spade = ToolKind::SiltSpade;
    let spade_life = spade.maximum() - SPADE_USES;
    require(
        live.game.equipment.durability(spade) == Some(spade_life),
        "fitting chisel reset spade wear",
    )?;
    film.shot(
        live,
        atlas,
        "fit-chisel",
        "Fit a Kiln Chisel / the worn spade moves to the rack",
        33,
    )
    .await?;
    film.caption = "Set and recover a fired brick to test the chisel".into();
    let sample = plot.at(1, 0, -1);
    film.place(live, atlas, sample, Brick).await?;
    film.harvest(live, atlas, sample, Brick).await?;
    require(
        worn(live, ToolKind::KilnChisel),
        "chisel did not earn exactly one use",
    )?;
    film.open(live, Panel::Trestle(plot.trestle()))?;
    let before = film.stock(&mut live.game);
    let equipment = &mut live.game.equipment;
    require(
        equipment.select(spade)
            && equipment.equipped() == Some((spade, spade_life))
            && worn(live, ToolKind::KilnChisel),
        "drawing the worn spade changed the rack or tool wear",
    )?;
    film.receipt(
        live,
        before,
        "draw worn tool",
        Some(plot.trestle()),
        "Silt Spade 50 in hand; Kiln Chisel 63 in rack; no fitting cost",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "draw-worn-spade",
        "Draw the 50-use spade / the 63-use chisel stays in the rack",
        38,
    )
    .await?;
    Ok(())
}

async fn fire(film: &mut Film, live: &mut Live, atlas: &Atlas, input: Block) -> Result<()> {
    let pos = film.plot.kiln();
    let firing = FIRINGS
        .iter()
        .find(|firing| firing.input == input)
        .ok_or("missing firing recipe")?;
    let before = film.stock(&mut live.game);
    let source = pocket(&live.game.inventory, input)?;
    let (kiln, kit) = live.game.machine_inventory(pos).ok_or("kiln missing")?;
    let fuel = kiln.stack(Slot::Fuel).ok_or("kiln fuel is empty")?;
    require(
        kit.cursor.is_none()
            && kiln.stack(Slot::Feed).is_none()
            && kiln.stack(Slot::Output).is_none(),
        "firing needs an empty cursor, feed and outlet",
    )?;
    kit.click(source, false);
    kiln.spread(kit, [Slot::Feed.pocket()], SpreadMode::OnePerPocket);
    if kit.cursor.is_some() {
        kit.click(source, false);
    }
    require(
        kiln.stack(Slot::Feed) == stack(input, 1),
        "kiln feed was not exactly one input",
    )?;
    film.receipt(live, before, "kiln load feed", Some(pos), input.name(), &[])?;
    film.caption = format!(
        "Firing {} into {}",
        input.name(),
        firing.output.block.name()
    );
    let limit = (usize::from(firing.ticks) + 2) * FPS;
    for _ in 0..limit {
        film.draw(live, atlas, Movement::default(), None).await?;
        let (kiln, _) = live.game.machine_inventory(pos).ok_or("kiln missing")?;
        if kiln.stack(Slot::Output) == Some(firing.output) {
            require(
                kiln.stack(Slot::Feed).is_none()
                    && kiln.stack(Slot::Fuel) == stack(fuel.block, fuel.count - 1),
                "kiln fired without consuming one feed and one fuel",
            )?;
            let delta = [
                (input, -1),
                (fuel.block, -1),
                (firing.output.block, i32::from(firing.output.count)),
            ];
            return film.receipt(
                live,
                before,
                "kiln firing",
                Some(pos),
                &film.caption.clone(),
                &delta,
            );
        }
    }
    Err(format!("kiln never fired {}", firing.output.block.name()).into())
}

async fn finish_outpost(film: &mut Film, live: &mut Live, atlas: &Atlas) -> Result<()> {
    let plot = film.plot;
    film.chapter = "specimen rail";
    film.open(live, Panel::FieldKit)?;
    for block in FINISHES {
        let recipe = recipe(block)?;
        live.game.inventory.toggle_pin(recipe);
        require(
            live.game.inventory.pinned(recipe),
            "finish recipe pin did not stick",
        )?;
        film.row(live, "pin recipe", None, recipe.id, &[], "")?;
    }
    crate::ui::set_field_kit_review_view(true);
    film.shot(
        live,
        atlas,
        "finish-pins",
        "Field Kit / pin the five finish recipes alongside Cut slate",
        35,
    )
    .await?;

    film.craft(live, ReedMat, 2, true)?;
    film.craft(live, RiftPaver, 1, false)?;
    film.craft(live, ChalkMosaic, 1, false)?;
    film.craft(live, MarbledBrick, 1, false)?;
    film.craft(live, Runway, 1, false)?;
    film.craft(live, CopperFacet, 1, false)?;
    film.shot(
        live,
        atlas,
        "finish-recipes",
        "Craft all five finishes / two batches of Reed Mats",
        38,
    )
    .await?;

    film.open(live, Panel::Cache(plot.cache()))?;
    let before = film.stock(&mut live.game);
    let source = pocket(&live.game.inventory, CinderBrick)?;
    let (cache, kit) = live
        .game
        .cache_inventory(plot.cache())
        .ok_or("outpost cache missing")?;
    cache.store_from_kit(kit, source);
    require(
        cache.slots.contains(&stack(CinderBrick, 1)) && kit.owned(CinderBrick) == 0,
        "spare kiln product did not reach the cache",
    )?;
    film.receipt(
        live,
        before,
        "store kiln product",
        Some(plot.cache()),
        "One spare Cinder Brick stored alongside the reserved starter stock",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "cache-receives-product",
        "Store a spare Cinder Brick in the outpost cache",
        30,
    )
    .await?;

    film.walk(
        live,
        atlas,
        &[plot.at(0, 0, -1), plot.at(0, 0, 0), plot.at(0, 0, 1)],
        "Approach the timber rail between the lamps",
    )
    .await?;
    film.caption = "Build the timber rail for the five finish samples".into();
    for x in -2..=2 {
        film.place(live, atlas, plot.at(x, 0, 2), Boards).await?;
    }
    for (x, block) in (-2..=2).zip(FINISHES) {
        film.caption = format!("Set the {} sample", block.name());
        film.place(live, atlas, plot.at(x, 1, 2), block).await?;
        for _ in 0..5 {
            film.draw(live, atlas, Movement::default(), None).await?;
        }
    }

    let inventory = &live.game.inventory;
    require(
        inventory.owned(Boards) == 2
            && inventory.owned(Glaze) == 1
            && [
                Log,
                Stone,
                Slate,
                Clay,
                Sand,
                Ember,
                Basalt,
                Chalk,
                Bloom,
                Brick,
                CinderBrick,
            ]
            .into_iter()
            .all(|block| inventory.owned(block) == 0),
        "gathered ingredient balance is incomplete",
    )?;
    film.row(
        live,
        "close out ingredients",
        None,
        "Harvested inputs accounted for: two spare sawn boards, one glaze and one cached Cinder Brick",
        &[],
        "",
    )?;

    film.walk(
        live,
        atlas,
        &[
            plot.at(0, 0, 0),
            plot.at(0, 0, -1),
            plot.stance(),
            plot.at(0, 0, -3),
            plot.at(0, 0, -4),
        ],
        "Step back from the specimen rail",
    )
    .await?;
    aim(live, center(plot.at(0, 1, 2)) - Vec3::Y * 0.26);
    film.shot(
        live,
        atlas,
        "five-finish-display",
        "Outpost specimen rail / five crafted finishes",
        57,
    )
    .await?;

    film.walk(
        live,
        atlas,
        &[plot.at(0, 0, -3), plot.stance()],
        "Return to the outpost stock panels",
    )
    .await?;
    film.open(live, Panel::FieldKit)?;
    let source = pocket(&live.game.inventory, Glaze)?;
    let before = film.stock(&mut live.game);
    live.game.inventory.click(source, false);
    require(
        live.game.inventory.cursor == stack(Glaze, 1),
        "could not hold the final glaze for save",
    )?;
    film.receipt(
        live,
        before,
        "carry stack across save",
        None,
        "One Blue Glaze in cursor",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "held-before-save",
        "Save with one Blue Glaze still held",
        27,
    )
    .await?;
    let restored = film.checkpoint(live, "field-kit-outpost.json")?;
    film.chapter = "reopened checkpoint";
    live.game = restored;
    live.renderer.clear();
    live.chips.clear();
    live.fauna.clear();
    live.ground_fauna.clear();
    live.mining.reset();
    live.notice = None;
    live.prime_view(atlas);

    film.open(live, Panel::FieldKit)?;
    film.shot(
        live,
        atlas,
        "reopened-kit",
        "Reopened save / recipe pins and held Blue Glaze",
        40,
    )
    .await?;
    film.open(live, Panel::Trestle(plot.trestle()))?;
    film.shot(
        live,
        atlas,
        "reopened-rack",
        "Reopened trestle / worn tools and rack restored",
        37,
    )
    .await?;
    film.open(live, Panel::Cache(plot.cache()))?;
    film.shot(
        live,
        atlas,
        "reopened-cache",
        "Reopened cache / starter reserves and fired Cinder Brick",
        37,
    )
    .await?;
    film.open(live, Panel::Machine(plot.kiln(), Kiln))?;
    film.shot(
        live,
        atlas,
        "reopened-kiln",
        "Reopened kiln / all three pockets clear after firing",
        37,
    )
    .await?;
    film.walk(
        live,
        atlas,
        &[plot.at(0, 0, -3), plot.at(0, 0, -4)],
        "Walk back to the restored specimen rail",
    )
    .await?;
    aim(live, center(plot.at(0, 1, 2)) - Vec3::Y * 0.26);
    film.shot(
        live,
        atlas,
        "reopened-outpost",
        "Reopened world / the five finishes remain in place",
        58,
    )
    .await
}

fn find_plot(game: &mut Expedition) -> Result<(Plot, Vec<Pos>)> {
    let start = game.player.position.floor().as_ivec3().to_array();
    let region = world::region_at(start);
    for dx in -3..=3 {
        for dz in -3..=3 {
            game.terrain.prepare([region[0] + dx, region[1] + dz]);
        }
    }
    let terrain = &game.terrain;
    let mut previous = HashMap::from([(start, start)]);
    let mut pending = VecDeque::from([start]);
    while let Some(stance) = pending.pop_front() {
        let [x, y, z] = stance;
        let plot = Plot([x, y, z + 2]);
        let distance = (x - start[0]).abs() + (z - start[2]).abs();
        if distance >= 3 && clear_plot(terrain, plot) {
            let mut path = vec![stance];
            let mut parent = previous[&stance];
            while parent != start {
                path.push(parent);
                parent = previous[&parent];
            }
            path.reverse();
            return Ok((plot, path));
        }
        for (dx, dz) in [(0, 1), (1, 0), (-1, 0), (0, -1)] {
            if (x + dx - start[0]).abs().max((z + dz - start[2]).abs()) > 32 {
                continue;
            }
            if let Some(next) = [0, -1, 1]
                .into_iter()
                .map(|dy| [x + dx, y + dy, z + dz])
                .find(|&pos| walkable(terrain, pos))
                && let std::collections::hash_map::Entry::Vacant(entry) = previous.entry(next)
            {
                entry.insert(stance);
                pending.push_back(next);
            }
        }
    }
    Err(format!(
        "no walkable outpost clearing near {start:?} for seed {}",
        terrain.seed
    )
    .into())
}

fn clear_plot(terrain: &Terrain, plot: Plot) -> bool {
    terrain.sample(plot.at(-1, -1, -1)) == Grass
        && terrain.sample(plot.at(-1, -2, -1)) == Dirt
        && (-3..=3).all(|x| {
            (-4..=2).all(|z| {
                walkable(terrain, plot.at(x, 0, z)) && terrain.sample(plot.at(x, 2, z)) == Air
            })
        })
}

fn walkable(terrain: &Terrain, [x, y, z]: Pos) -> bool {
    terrain.sample([x, y - 1, z]).solid()
        && terrain.sample([x, y, z]) == Air
        && terrain.sample([x, y + 1, z]) == Air
}

fn feet(pos: Pos) -> Vec3 {
    center(pos) - Vec3::Y * 0.5
}

fn recipe(block: Block) -> Result<&'static Recipe> {
    RECIPES
        .iter()
        .find(|recipe| recipe.output.block == block)
        .ok_or_else(|| format!("no Field Kit recipe for {}", block.name()).into())
}

fn pocket(kit: &Inventory, block: Block) -> Result<usize> {
    kit.slots
        .iter()
        .position(|slot| slot.is_some_and(|stack| stack.block == block))
        .ok_or_else(|| format!("no {} in belt or pack", block.name()).into())
}

fn empty_pack(kit: &Inventory) -> Result<usize> {
    kit.slots[BELT..]
        .iter()
        .position(Option::is_none)
        .map(|index| BELT + index)
        .ok_or_else(|| "no empty pack pocket".into())
}

fn worn(live: &Live, kind: ToolKind) -> bool {
    live.game.equipment.durability(kind) == Some(kind.maximum() - 1)
}

fn stack(block: Block, count: u16) -> Option<Stack> {
    (count != 0).then_some(Stack { block, count })
}

fn cost(inputs: &[(Block, u16)], batches: u16) -> Vec<(Block, i32)> {
    inputs
        .iter()
        .map(|&(block, count)| (block, -i32::from(count) * i32::from(batches)))
        .collect()
}

fn csv(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn require(condition: bool, message: impl Into<String>) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(message.into().into())
    }
}
