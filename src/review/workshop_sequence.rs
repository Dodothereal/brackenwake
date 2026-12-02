use std::io::Write;
use std::path::Path;

use macroquad::prelude::*;

use crate::art::Atlas;
use crate::inventory::{BELT, Stack};
use crate::player::Hit;
use crate::session::Expedition;
use crate::workshop::{Facing, RunwaySupply, Slot};
use crate::world::{Block, Pos};
use crate::{Live, Panel};

use super::{Result, aim, center, craft_block, log};

pub const START: usize = 520;
pub const END: usize = START + 390;
const FINISHED: [Block; 3] = [Block::Brick, Block::Glaze, Block::CinderBrick];
const RAW: [Block; 3] = [Block::Clay, Block::Sand, Block::Basalt];

#[derive(Default)]
pub struct Sequence {
    bench: Pos,
}

impl Sequence {
    pub fn frame(
        &mut self,
        live: &mut Live,
        atlas: &Atlas,
        dir: &Path,
        trace: &mut impl Write,
        frame: usize,
        now: f32,
    ) -> Result<Option<Panel>> {
        let local = frame - START;
        if local == 0 {
            self.bench = prepare_bench(live)?;
            live.notify("Workshop survey / prepared field bench", now);
            log(
                trace,
                live,
                frame,
                "workshop fixture",
                "crafted and placed a cache to kiln circuit on a prepared gallery",
            )?;
        }
        let source = offset(self.bench, 0, 0, 0);
        let kiln = offset(self.bench, 2, 0, 0);
        let outlet = offset(self.bench, 3, 0, 0);
        let sink = offset(self.bench, 5, 0, 0);

        match local {
            34 => {
                let (machine, kit) = live
                    .game
                    .machine_inventory(kiln)
                    .ok_or("missing Draft Kiln")?;
                let cursor = kit.cursor;
                kit.cursor = Some(Stack {
                    block: Block::Log,
                    count: 3,
                });
                machine.click(Slot::Fuel, kit, false);
                if kit.cursor.is_some() {
                    return Err("kiln did not accept the fuel".into());
                }
                kit.cursor = cursor;
                live.notify("Fuel loaded / three firings", now);
                log(
                    trace,
                    live,
                    frame,
                    "fuel",
                    "loaded three logs through the kiln pocket",
                )?;
            }
            56 => {
                let (cache, kit) = live
                    .game
                    .cache_inventory(source)
                    .ok_or("missing supply cache")?;
                let cursor = kit.cursor;
                for (i, block) in RAW.into_iter().enumerate() {
                    kit.cursor = Some(Stack { block, count: 1 });
                    cache.click(kit, i, false);
                    if kit.cursor.is_some() {
                        return Err("source cache rejected its prepared charge".into());
                    }
                }
                kit.cursor = cursor;
                live.notify("Clay, sand and basalt queued for firing", now);
                log(
                    trace,
                    live,
                    frame,
                    "supply",
                    "stocked one of each feedstock in the source cache",
                )?;
            }
            127 => {
                let kiln_state = live
                    .game
                    .machine_inventory(kiln)
                    .ok_or("missing Draft Kiln")?
                    .0;
                let output = Some(Stack {
                    block: Block::Brick,
                    count: 2,
                });
                if kiln_state.stack(Slot::Output) != output
                    || !live
                        .game
                        .cache_inventory(sink)
                        .ok_or("missing receiving cache")?
                        .0
                        .is_empty()
                {
                    return Err("the controlled outlet did not retain the first firing".into());
                }
                let checkpoint = dir.join("workshop-midpoint.json");
                live.game.save(&checkpoint)?;
                live.game = Expedition::load(&checkpoint)?;
                if live
                    .game
                    .machine_inventory(kiln)
                    .ok_or("reloaded kiln missing")?
                    .0
                    .stack(Slot::Output)
                    != output
                    || live
                        .game
                        .machine_inventory(outlet)
                        .ok_or("reloaded outlet missing")?
                        .0
                        .filter
                        != Some(Block::Glaze)
                {
                    return Err("reloaded workshop lost its filter or buffered firing".into());
                }
                live.renderer.clear();
                live.stream(atlas, 81);
                live.notify("Reopened expedition / blocked firing retained", now);
                log(
                    trace,
                    live,
                    frame,
                    "blocked and reloaded",
                    "two bricks held in kiln and output filter survived restart",
                )?;
            }
            156 => {
                if live.game.runway_supply(outlet)
                    != (RunwaySupply::Rejected {
                        stack: Stack {
                            block: Block::Brick,
                            count: 2,
                        },
                        filter: Block::Glaze,
                    })
                {
                    return Err("outlet failed to diagnose the queued brick and filter".into());
                }
                log(
                    trace,
                    live,
                    frame,
                    "diagnose filter",
                    "outlet identified two queued bricks rejected by the Blue Glaze filter",
                )?;
            }
            161 => {
                let (machine, _) = live
                    .game
                    .machine_inventory(outlet)
                    .ok_or("missing outlet runway")?;
                machine.filter = None;
                live.notify(
                    "Filter cleared / material moving to the receiving cache",
                    now,
                );
                log(
                    trace,
                    live,
                    frame,
                    "unblock",
                    "cleared the outlet filter and released the retained bricks",
                )?;
            }
            315 => {
                self.verify_delivery(&mut live.game, 2)?;
                live.notify("Delivery complete / three fired materials", now);
                log(
                    trace,
                    live,
                    frame,
                    "delivered",
                    "receiving cache contains two Brick two Blue Glaze and two Cinder Brick",
                )?;
            }
            338 => {
                for (i, block) in FINISHED.into_iter().enumerate() {
                    let (cache, kit) = live
                        .game
                        .cache_inventory(sink)
                        .ok_or("receiver is missing")?;
                    let pocket = cache
                        .slots
                        .iter()
                        .position(|s| s.is_some_and(|s| s.block == block))
                        .ok_or("finished material missing from receiver")?;
                    let free = kit
                        .slots
                        .iter()
                        .position(Option::is_none)
                        .ok_or("no display-sample pocket")?;
                    if kit.cursor.is_some() {
                        return Err("display-sample cursor is occupied".into());
                    }
                    cache.click(kit, pocket, true);
                    if kit.cursor != Some(Stack { block, count: 1 }) {
                        return Err(
                            "could not split one finished material from the receiver".into()
                        );
                    }
                    kit.click(free, false);
                    place(live, display_sample(self.bench, i), block)?;
                }
                live.notify(
                    "First production samples / Brick, Blue Glaze, Cinder Brick",
                    now,
                );
                log(
                    trace,
                    live,
                    frame,
                    "place production samples",
                    "split one of each fired block from the cache and placed it on the gallery",
                )?;
            }
            _ => {}
        }

        let target = center(self.bench) + vec3(2.6, 0.1, 0.0);
        let view = if (37..70).contains(&local) || (111..152).contains(&local) {
            (
                center(kiln) + vec3(2.3, 1.4, -2.6),
                center(kiln),
                Some(Panel::Machine(kiln, Block::Kiln)),
            )
        } else if (152..178).contains(&local) {
            (
                center(outlet) + vec3(0.1, 1.7, -2.5),
                center(outlet),
                Some(Panel::Machine(outlet, Block::Runway)),
            )
        } else if (315..337).contains(&local) {
            (
                center(sink) + vec3(0.1, 1.1, -2.8),
                center(sink),
                Some(Panel::Cache(sink)),
            )
        } else if local >= 338 {
            let time = (local - 338) as f32 * 0.057;
            let sample = center(display_sample(self.bench, 1));
            (
                sample + vec3(1.0 + time.cos() * 1.1, 2.4, -4.4),
                sample,
                None,
            )
        } else {
            let time = local as f32 * 0.045;
            (
                target + vec3(4.0 + time.sin() * 2.4, 3.2 + time.cos() * 0.6, -6.8),
                target,
                None,
            )
        };
        let eye_height = live.game.player.eye().y - live.game.player.position.y;
        live.game.player.position = view.0 - Vec3::Y * eye_height;
        live.game.player.velocity = Vec3::ZERO;
        live.game.player.flying = true;
        aim(live, view.1);
        Ok(view.2)
    }

    pub fn verify(&self, game: &mut Expedition) -> Result<()> {
        self.verify_delivery(game, 1)?;
        for (i, block) in FINISHED.into_iter().enumerate() {
            if game.terrain.sample(display_sample(self.bench, i)) != block {
                return Err("placed production sample missing after reload".into());
            }
        }
        Ok(())
    }

    fn verify_delivery(&self, game: &mut Expedition, per_item: u16) -> Result<()> {
        let (cache, _) = game
            .cache_inventory(offset(self.bench, 5, 0, 0))
            .ok_or("receiving cache missing")?;
        let expected = cache
            .slots
            .iter()
            .flatten()
            .map(|stack| stack.count)
            .sum::<u16>()
            == 3 * per_item
            && FINISHED.into_iter().all(|block| {
                cache
                    .slots
                    .iter()
                    .flatten()
                    .filter(|s| s.block == block)
                    .map(|s| s.count)
                    .sum::<u16>()
                    == per_item
            });
        if !expected {
            let got: Vec<_> = cache.slots.iter().flatten().copied().collect();
            return Err(
                format!("the three firings did not reach the receiving cache: {got:?}").into(),
            );
        }
        let kiln = game
            .machine_inventory(offset(self.bench, 2, 0, 0))
            .ok_or("kiln missing")?
            .0;
        if !kiln.empty() {
            return Err("kiln must finish with its feed fuel and outlet empty".into());
        }
        Ok(())
    }
}

fn prepare_bench(live: &mut Live) -> Result<Pos> {
    let terrain = &mut live.game.terrain;
    for x in -2..=2 {
        for z in -2..=3 {
            terrain.prepare([x, z]);
        }
    }

    let mut site = None;
    'sites: for y in 12..=54 {
        for z in [24, 21, 28, 17, 33] {
            for x in [-4, -8, 2, -13, 9] {
                let clear = (-1..=9).all(|dx| {
                    (-8..=2).all(|dz| {
                        (0..=4).all(|dy| terrain.sample([x + dx, y + dy, z + dz]) == Block::Air)
                    })
                });
                if clear {
                    site = Some([x, y, z]);
                    break 'sites;
                }
            }
        }
    }
    let site = site.ok_or("no open workshop gallery site")?;
    live.game.player.position = center(site) + vec3(1.0, 3.0, -6.0);

    for (block, count) in [
        (Block::Boards, 96),
        (Block::Stone, 55),
        (Block::Brick, 2),
        (Block::Lamp, 6),
    ] {
        if live.game.inventory.insert(block, count) != 0 {
            return Err("the workshop fixture supplies did not fit".into());
        }
    }
    if !craft_block(live, Block::Slate)
        || !craft_block(live, Block::Slate)
        || !craft_block(live, Block::Runway)
        || !craft_block(live, Block::Runway)
        || !craft_block(live, Block::Kiln)
        || !craft_block(live, Block::Cache)
        || !craft_block(live, Block::Cache)
    {
        return Err("workshop fixture recipes could not be completed".into());
    }
    for dx in -1..=6 {
        for dz in -2..=2 {
            let p = offset(site, dx, -1, dz);
            if !live.game.terrain.sample(p).selectable() {
                let block = if dz.abs() == 2 {
                    Block::Stone
                } else {
                    Block::Boards
                };
                place(live, p, block)?;
            }
        }
    }
    for (dx, dz) in [(-1, -2), (-1, 2), (6, -2), (6, 2)] {
        for dy in (-6..=-2).rev() {
            let p = offset(site, dx, dy, dz);
            if live.game.terrain.sample(p).selectable() {
                break;
            }
            place(live, p, Block::Stone)?;
        }
    }
    for (i, block) in [
        Block::Cache,
        Block::Runway,
        Block::Kiln,
        Block::Runway,
        Block::Runway,
        Block::Cache,
    ]
    .into_iter()
    .enumerate()
    {
        let p = offset(site, i as i32, 0, 0);
        place(live, p, block)?;
        if let Some((machine, _)) = live.game.machine_inventory(p) {
            machine.facing = Facing::West;
        }
    }
    live.game
        .machine_inventory(offset(site, 3, 0, 0))
        .ok_or("missing outlet runway")?
        .0
        .filter = Some(Block::Glaze);
    for (dx, dz) in [(-1, -2), (-1, 2), (6, -2), (6, 2)] {
        place(live, offset(site, dx, 0, dz), Block::Lamp)?;
    }
    live.game.inventory.selected = 0;
    Ok(site)
}

fn place(live: &mut Live, pos: Pos, block: Block) -> Result<()> {
    let has = |slot: &Option<Stack>| slot.is_some_and(|stack| stack.block == block);
    let pockets = &mut live.game.inventory.slots;
    let selected = if let Some(i) = pockets[..BELT].iter().position(has) {
        i
    } else {
        let from = pockets[BELT..]
            .iter()
            .position(has)
            .ok_or_else(|| format!("no {} for workshop fixture", block.name()))?
            + BELT;
        pockets.swap(BELT - 1, from);
        BELT - 1
    };
    live.game.inventory.selected = selected;
    let old = live.game.build(Hit {
        block: offset(pos, 0, -1, 0),
        adjacent: pos,
        distance: 0.0,
    })?;
    if old != block {
        return Err("workshop fixture placed a different block".into());
    }
    live.renderer.invalidate(pos);
    Ok(())
}

fn display_sample(bench: Pos, index: usize) -> Pos {
    offset(bench, index as i32 + 1, 0, -1)
}

fn offset([x, y, z]: Pos, dx: i32, dy: i32, dz: i32) -> Pos {
    [x + dx, y + dy, z + dz]
}

pub async fn benchmark(live: &mut Live, atlas: &Atlas, path: &Path) -> Result<()> {
    use std::fs::{self, File};
    use std::io::BufWriter;
    use std::time::Instant;

    use crate::SIM_STEP;
    use crate::player::Movement;

    let bench = prepare_bench(live)?;
    let source = offset(bench, 0, 0, 0);
    let kiln = offset(bench, 2, 0, 0);
    let outlet = offset(bench, 3, 0, 0);
    let sink = offset(bench, 5, 0, 0);
    live.game
        .cache_inventory(source)
        .ok_or("missing source")?
        .0
        .slots[0] = Some(Stack {
        block: Block::Clay,
        count: 32,
    });
    live.game
        .machine_inventory(outlet)
        .ok_or("missing outlet")?
        .0
        .filter = None;
    let (machine, kit) = live.game.machine_inventory(kiln).ok_or("missing kiln")?;
    kit.cursor = Some(Stack {
        block: Block::Log,
        count: 32,
    });
    machine.click(Slot::Fuel, kit, false);
    live.stream(atlas, 81);

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut trace = BufWriter::new(File::create(path)?);
    writeln!(
        trace,
        "frame,frame_ms,simulation_ms,submit_ms,pulse,delivered"
    )?;
    let target = center(bench) + vec3(2.6, 0.1, 0.0);
    let eye_height = live.game.player.eye().y - live.game.player.position.y;
    live.game.player.flying = true;
    let mut delivered = 0;
    for frame in 0..750 {
        let time = frame as f32 / 60.0;
        live.game.player.position =
            target + vec3(4.0 + (time * 0.7).sin() * 2.4, 3.2, -6.8) - Vec3::Y * eye_height;
        aim(live, target);

        let phase = live.game.workshop_phase();
        let start = Instant::now();
        for _ in 0..2 {
            live.tick(Movement::default(), SIM_STEP, time);
        }
        let simulation_ms = start.elapsed().as_secs_f64() * 1_000.0;
        let pulse = u8::from(live.game.workshop_phase() < phase);
        let start = Instant::now();
        live.draw(atlas, time, true, false, false);
        unsafe { get_internal_gl() }.flush();
        let submit_ms = start.elapsed().as_secs_f64() * 1_000.0;
        next_frame().await;
        if frame >= 30 {
            delivered = live
                .game
                .cache_inventory(sink)
                .ok_or("missing receiver")?
                .0
                .slots
                .iter()
                .flatten()
                .map(|stack| stack.count)
                .sum::<u16>();
            let frame_ms = f64::from(get_frame_time()) * 1_000.0;
            writeln!(
                trace,
                "{},{frame_ms:.5},{simulation_ms:.5},{submit_ms:.5},{pulse},{delivered}",
                frame - 30
            )?;
        }
    }
    trace.flush()?;
    if delivered == 0 {
        return Err("the benchmark circuit did not deliver material".into());
    }
    println!(
        "Recorded 720 operating workshop frames in {}",
        path.display()
    );
    Ok(())
}
