use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use macroquad::prelude::*;

use crate::art::Atlas;
use crate::environment;
use crate::ground_fauna::GroundFaunaState;
use crate::inventory::BELT;
use crate::player::{Movement, Player, raycast};
use crate::session::Expedition;
use crate::world::{self, Block, Pos, Realm};
use crate::{Live, SIM_HZ, SIM_STEP};

use super::{Encoder, FPS, Result, aim, log, view_turn};

fn storm_peak(realm: Realm, seed: u64) -> Result<u64> {
    let peak = (90..1_350)
        .step_by(5)
        .map(|seconds| {
            let tick = seconds * SIM_HZ;
            (tick, environment::weather(realm, seed, tick).density)
        })
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .expect("non-empty search range");
    if peak.1 < 0.53 {
        return Err(format!("no seeded weather front found in {}", realm.name()).into());
    }
    Ok(peak.0)
}

pub async fn benchmark(live: &mut Live, atlas: &Atlas, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut trace = BufWriter::new(File::create(path)?);
    writeln!(
        trace,
        "realm,condition,frame,frame_ms,step_ms,submit_ms,weather_density"
    )?;
    let seed = live.game.terrain.seed;
    let mut time = 0.0;
    for realm in Realm::ALL {
        let peak = storm_peak(realm, seed)?;
        for (case, tick) in [("clear", 0), ("weather", peak)] {
            live.arrive(realm, time);
            live.travel_flash = 0.0;
            live.game.set_environment_tick_for_review(tick);
            live.stream(atlas, 81);
            let yaw = live.game.player.yaw;
            for frame in 0..150 {
                time += 1.0 / 60.0;
                live.game.player.yaw = yaw + (frame as f32 * 0.018).sin() * 0.46;
                let start_step = Instant::now();
                for _ in 0..2 {
                    live.tick(Movement::default(), SIM_STEP, time);
                }
                let step_ms = start_step.elapsed().as_secs_f64() * 1_000.0;
                let start_draw = Instant::now();
                live.draw(atlas, time, true, false, false);
                unsafe { get_internal_gl() }.flush();
                let submit_ms = start_draw.elapsed().as_secs_f64() * 1_000.0;
                next_frame().await;
                if frame >= 30 {
                    let frame_ms = f64::from(get_frame_time()) * 1_000.0;
                    let density = live.game.weather().density;
                    writeln!(
                        trace,
                        "{},{case},{},{frame_ms:.5},{step_ms:.5},{submit_ms:.5},{density:.4}",
                        realm.name(),
                        frame - 30
                    )?;
                }
            }
        }
    }
    trace.flush()?;
    println!(
        "Recorded 720 clear and peak weather frames in {}",
        path.display()
    );
    Ok(())
}

struct Recording {
    folder: PathBuf,
    trace: BufWriter<File>,
    encoder: Option<Encoder>,
    index: usize,
}

impl Recording {
    fn open(folder: &Path, encoder: Option<&Path>) -> Result<Self> {
        fs::create_dir_all(folder)?;
        let mut trace = BufWriter::new(File::create(folder.join("living-route.csv"))?);
        writeln!(trace, "frame,realm,action,result")?;
        let encoder = encoder
            .map(|path| Encoder::new(path, &folder.join("living-terrain.mp4")))
            .transpose()?;
        Ok(Self {
            folder: folder.into(),
            trace,
            encoder,
            index: 0,
        })
    }

    fn time(&self) -> f32 {
        self.index as f32 / FPS as f32
    }

    fn note(&mut self, live: &Live, action: &str, result: &str) -> Result<()> {
        log(&mut self.trace, live, self.index, action, result)?;
        Ok(())
    }

    async fn frame(
        &mut self,
        live: &mut Live,
        atlas: &Atlas,
        movement: Movement,
        photograph: Option<&str>,
    ) -> Result<()> {
        let now = self.time();
        for _ in 0..SIM_HZ / FPS as u64 {
            live.tick(movement, SIM_STEP, now);
        }
        live.stream(atlas, 2);
        live.draw(atlas, now, true, false, false);
        if photograph.is_some() || self.encoder.is_some() {
            let frame = get_screen_data();
            if let Some(name) = photograph {
                frame.export_png(&self.folder.join(format!("{name}.png")).to_string_lossy());
            }
            if let Some(encoder) = &mut self.encoder {
                encoder.frame(&frame)?;
            }
        }
        self.index += 1;
        next_frame().await;
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.trace.flush()?;
        if let Some(encoder) = self.encoder.take() {
            encoder.finish()?;
        }
        println!(
            "Recorded {} Living Terrain frames in {}",
            self.index,
            self.folder.display()
        );
        Ok(())
    }
}

pub async fn record(
    live: &mut Live,
    atlas: &Atlas,
    directory: &Path,
    encoder: Option<&Path>,
) -> Result<()> {
    let mut film = Recording::open(directory, encoder)?;
    daylight(&mut film, live, atlas).await?;
    for (index, realm) in Realm::ALL.into_iter().enumerate() {
        observe_weather(&mut film, live, atlas, realm, index).await?;
        observe_ground_life(&mut film, live, atlas, realm, index).await?;
        walk_cave(&mut film, live, atlas, realm, index).await?;
    }
    film.finish()
}

async fn daylight(film: &mut Recording, live: &mut Live, atlas: &Atlas) -> Result<()> {
    live.arrive(Realm::Lowlands, film.time());
    live.travel_flash = 0.0;
    live.stream(atlas, 81);
    live.game.player.pitch = -0.035;
    live.notify("Lowlands / day to night time-lapse", film.time());
    film.note(live, "daylight sweep", "one lookout over the same terrain")?;
    const SECONDS: u64 = 384;
    const FRAMES: u64 = 168;
    for frame in 0..FRAMES {
        let tick = frame * SECONDS * SIM_HZ / (FRAMES - 1);
        live.game.set_environment_tick_for_review(tick);
        let name = match frame {
            4 => Some("01-lowlands-daylight"),
            84 => Some("02-lowlands-dusk"),
            158 => Some("03-lowlands-night"),
            _ => None,
        };
        film.frame(live, atlas, Movement::default(), name).await?;
    }
    Ok(())
}

async fn observe_weather(
    film: &mut Recording,
    live: &mut Live,
    atlas: &Atlas,
    realm: Realm,
    index: usize,
) -> Result<()> {
    const WEATHER: [&str; 3] = ["Rain", "Ashfall", "Spindrift"];
    const PHOTOS: [&str; 3] = [
        "04-lowlands-rain",
        "05-cinderdeep-ash",
        "06-skyreach-spindrift",
    ];
    live.arrive(realm, film.time());
    live.game
        .set_environment_tick_for_review(storm_peak(realm, live.game.terrain.seed)?);
    live.stream(atlas, 81);
    let yaw = live.game.player.yaw;
    live.notify(
        format!("{} / {}", realm.name(), WEATHER[index]),
        film.time(),
    );
    film.note(
        live,
        "weather",
        &format!(
            "{} at seeded density {:.2}",
            WEATHER[index],
            live.game.weather().density
        ),
    )?;
    for frame in 0..100 {
        live.game.player.yaw = yaw + (frame as f32 * 0.045 - 1.0).sin() * 0.30;
        film.frame(
            live,
            atlas,
            Movement::default(),
            (frame == 38).then_some(PHOTOS[index]),
        )
        .await?;
    }

    Ok(())
}

async fn observe_ground_life(
    film: &mut Recording,
    live: &mut Live,
    atlas: &Atlas,
    realm: Realm,
    index: usize,
) -> Result<()> {
    const PHOTOS: [&str; 3] = [
        "07-lowlands-reedcrown",
        "08-cinderdeep-kilnback",
        "09-skyreach-spindler",
    ];
    live.arrive(realm, film.time());
    live.travel_flash = 0.0;
    live.game.set_environment_tick_for_review(0);
    live.stream(atlas, 81);
    let landmarks = crate::ground_fauna::arrival_encounters(&live.game.terrain);
    let habitat = landmarks
        .into_iter()
        .flatten()
        .next()
        .ok_or("no ground habitat near camp")?;
    aim(live, habitat + Vec3::Y * 0.65);
    let mut before = None;
    let mut reactive = None;
    let mut path = VecDeque::new();
    let mut photograph = None;
    for frame in 0..152 {
        let position = live.game.player.position;
        let mut movement = Movement::default();
        if let Some(target) = live.ground_fauna.nearest_observation(position) {
            if before.is_none() {
                before = Some(target.species);
                live.notify(
                    format!("{} / observe from the trail", target.species),
                    film.time(),
                );
                film.note(live, "wildlife encounter", target.species)?;
            }
            if matches!(
                target.state,
                GroundFaunaState::Alert | GroundFaunaState::BackAway | GroundFaunaState::Shelter
            ) && reactive.is_none()
            {
                reactive = Some(target.state);
                photograph = Some(frame + 6);
                film.note(
                    live,
                    "wildlife response",
                    &format!(
                        "{} reacts to approach with {:?}",
                        target.species, target.state
                    ),
                )?;
            }
            aim(live, target.look_at);
            if frame > 24 && reactive.is_none() {
                if path
                    .front()
                    .is_some_and(|&point| arrived(position, feet(point)))
                {
                    path.pop_front();
                }
                if path.is_empty() && frame % 8 == 1 {
                    path = wildlife_path(live, target.position, target.look_at);
                }
                if let Some(&next) = path.front() {
                    movement = movement_toward(&live.game.player, feet(next));
                }
            }
        }
        film.frame(
            live,
            atlas,
            movement,
            (Some(frame) == photograph).then_some(PHOTOS[index]),
        )
        .await?;
    }
    if before.is_none() {
        return Err(format!("ground wildlife did not assemble in {}", realm.name()).into());
    }
    if reactive.is_none() || photograph.is_some_and(|frame| frame >= 152) {
        return Err(format!("no filmed wildlife reaction in {}", realm.name()).into());
    }
    Ok(())
}

fn wildlife_path(live: &Live, target: Vec3, look: Vec3) -> VecDeque<Pos> {
    let terrain = &live.game.terrain;
    let [x, _, z] = live.game.player.position.floor().as_ivec3().to_array();
    let start = [x, live.game.player.position.y.round() as i32, z];
    let mut pending = VecDeque::from([start]);
    let mut previous = HashMap::from([(start, start)]);
    while let Some(at @ [x, y, z]) = pending.pop_front() {
        let position = feet(at);
        let eye = Player::new(position).eye();
        let delta = look - eye;
        if position.distance(target) < 2.85
            && raycast(eye, delta, (delta.length() - 0.12).max(0.0), |p| {
                terrain.sample(p)
            })
            .is_none()
        {
            let mut at = at;
            let mut route = VecDeque::new();
            while at != start {
                route.push_front(at);
                at = previous[&at];
            }
            return route;
        }
        for (dx, dz) in [(0, 1), (-1, 0), (1, 0), (0, -1)] {
            if (x + dx - start[0]).abs().max((z + dz - start[2]).abs()) > 14 {
                continue;
            }
            for dy in [0, -1, 1] {
                let next = [x + dx, y + dy, z + dz];
                if (y + dy - start[1]).abs() <= 8
                    && !previous.contains_key(&next)
                    && world::cave_walkable(next, |p| terrain.sample(p))
                {
                    previous.insert(next, at);
                    pending.push_back(next);
                }
            }
        }
    }
    VecDeque::new()
}

async fn walk_cave(
    film: &mut Recording,
    live: &mut Live,
    atlas: &Atlas,
    realm: Realm,
    index: usize,
) -> Result<()> {
    const ENTRANCES: [&str; 3] = [
        "10-clayfold-entrance",
        "13-red-sill-entrance",
        "16-chalkglass-entrance",
    ];
    const UNLIT: [&str; 3] = [
        "11-clayfold-chamber",
        "14-red-sill-chamber",
        "17-chalkglass-chamber",
    ];
    const LIT: [&str; 3] = ["12-clayfold-lamp", "15-red-sill-lamp", "18-chalkglass-lamp"];
    live.arrive(realm, film.time());
    live.travel_flash = 0.0;
    live.game
        .set_environment_tick_for_review(storm_peak(realm, live.game.terrain.seed)?);
    let cave = live
        .game
        .terrain
        .cave_route()
        .cloned()
        .ok_or("review route requires current terrain")?;
    live.stream(atlas, 81);
    for &pos in cave.approach.iter().chain(&cave.waypoints) {
        live.game.terrain.prepare(world::region_at(pos));
        if !world::cave_walkable(pos, |p| live.game.terrain.sample(p)) {
            return Err(format!("{} has a blocked route at {pos:?}", cave.name).into());
        }
    }

    let carried = live.game.inventory.slots[..BELT]
        .iter()
        .position(|slot| slot.is_some_and(|stack| stack.block == Block::Lamp))
        .ok_or("the field belt has no lamp")?;
    let stowed = live.game.inventory.slots[..BELT]
        .iter()
        .position(|slot| slot.is_none_or(|stack| stack.block != Block::Lamp))
        .ok_or("the field belt has no way to stow the lamp")?;
    live.game.inventory.selected = stowed;
    live.notify(
        format!("{} / follow the compass from camp", cave.name),
        film.time(),
    );
    film.note(live, "leave camp", cave.name)?;
    if let Some(&next) = cave.approach.get(1) {
        aim(live, feet(next) + Vec3::Y * 1.4);
    }
    for &pos in cave.approach.iter().skip(1) {
        walk_to(film, live, atlas, cave.name, pos).await?;
    }
    if cave.entrance != *cave.approach.last().ok_or("missing approach")? {
        return Err("the planned approach does not end at the cave mouth".into());
    }
    film.note(
        live,
        "reached entrance",
        "walked from camp using normal movement and collision",
    )?;
    if let Some(&next) = cave.waypoints.get(2) {
        aim(live, feet(next) + Vec3::Y * 1.3);
    }
    for frame in 0..22 {
        film.frame(
            live,
            atlas,
            Movement::default(),
            (frame == 10).then_some(ENTRANCES[index]),
        )
        .await?;
    }
    let first_bend = (realm == Realm::Cinderdeep)
        .then(|| {
            cave.waypoints
                .windows(2)
                .position(|pair| pair[0][0] != pair[1][0])
        })
        .flatten()
        .map(|from| from + 1);
    for (step, &pos) in cave.waypoints.iter().enumerate().skip(1) {
        if first_bend == Some(step) {
            aim(live, feet(pos) + Vec3::Y * 0.1);
            film.frame(
                live,
                atlas,
                Movement::default(),
                Some("21-red-sill-marked-descent"),
            )
            .await?;
        }
        walk_to(film, live, atlas, cave.name, pos).await?;
        if first_bend == Some(step) {
            film.note(
                live,
                "followed the tread lights",
                "the belt lamp stayed stowed through the first turn",
            )?;
            live.game.inventory.selected = carried;
            live.notify("Carried lamp / light for the descent", film.time());
            film.note(
                live,
                "carry a lamp",
                "the equipped lamp lights the lower passage",
            )?;
        }
        if first_bend.is_some_and(|bend| step == bend + 2) {
            film.frame(
                live,
                atlas,
                Movement::default(),
                Some("20-red-sill-carried-lamp"),
            )
            .await?;
        }
    }
    if !live.game.cave_surveyed() || live.game.player.flying {
        return Err(format!("{} was not surveyed on foot", cave.name).into());
    }
    film.note(
        live,
        "survey complete",
        "grounded visit persisted independently for this realm",
    )?;

    live.game.inventory.selected = stowed;
    // The last waypoint may have been reached during a descent. Give normal
    // gravity time to settle before selecting a face for the matched photos.
    for _ in 0..8 {
        film.frame(live, atlas, Movement::default(), None).await?;
    }
    let previous = vec2(live.game.player.yaw, live.game.player.pitch);
    live.game.player.yaw = chamber_view(live);
    let preferred_distance = if realm == Realm::Cinderdeep {
        2.75
    } else {
        0.0
    };
    aim_for_lamp(live, &cave.waypoints, preferred_distance)
        .ok_or_else(|| format!("no clear lamp surface in {}", cave.name))?;
    let build_pitch = live.game.player.pitch;
    let build_yaw = live.game.player.yaw;
    let photo_yaw = build_yaw
        + if realm == Realm::Cinderdeep {
            0.36
        } else {
            0.0
        };
    for angle in view_turn(previous, vec2(photo_yaw, -0.20)) {
        live.game.player.yaw = angle.x;
        live.game.player.pitch = angle.y;
        film.frame(live, atlas, Movement::default(), None).await?;
    }
    live.game.player.yaw = photo_yaw;
    live.game.player.pitch = -0.20;
    for frame in 0..28 {
        film.frame(
            live,
            atlas,
            Movement::default(),
            (frame == 19).then_some(UNLIT[index]),
        )
        .await?;
    }
    live.game.player.yaw = build_yaw;
    live.game.player.pitch = build_pitch;
    live.game.inventory.selected = carried;
    let lamp = live.hit().ok_or("lost the planned lamp surface")?.adjacent;
    if cave
        .waypoints
        .iter()
        .any(|&[x, _, z]| x == lamp[0] && z == lamp[2])
    {
        return Err("the planned lamp would obstruct the walking route".into());
    }
    if live.interact(true, film.time()) != Some(Block::Lamp) {
        return Err(format!("a normal build action failed in {}", cave.name).into());
    }
    live.game.inventory.selected = stowed;
    live.game.player.yaw = photo_yaw;
    live.game.player.pitch = -0.20;
    film.note(
        live,
        "place a lamp",
        "normal raycast placement inside the chamber",
    )?;
    for frame in 0..58 {
        film.frame(
            live,
            atlas,
            Movement::default(),
            (frame == 38).then_some(LIT[index]),
        )
        .await?;
    }

    let path = film
        .folder
        .join(format!("cave-{}.json", realm.name().to_ascii_lowercase()));
    live.game.save(&path)?;
    let mut restored = Expedition::load(&path)?;
    restored.terrain.prepare(world::region_at(lamp));
    if restored.terrain.sample(lamp) != Block::Lamp {
        return Err(format!("{} lost the lamp at {lamp:?}", cave.name).into());
    }
    if !restored.cave_surveyed() {
        return Err(format!("{} lost its survey after reload", cave.name).into());
    }
    if restored.weather().seconds != live.game.weather().seconds
        || restored.terrain.generator_version() != world::GENERATOR_VERSION
    {
        return Err(format!("{} reloaded with a different clock or generator", cave.name).into());
    }
    if !restored
        .player
        .position
        .abs_diff_eq(live.game.player.position, 0.00001)
    {
        return Err(format!(
            "{} moved the explorer on reload from {:?} to {:?}",
            cave.name, live.game.player.position, restored.player.position
        )
        .into());
    }
    film.note(
        live,
        "reload inspected",
        "placed lamp, survey, realm clock, and player location verified",
    )?;
    if realm == Realm::Skyreach {
        live.game = restored;
        live.renderer.clear();
        live.fauna.clear();
        live.ground_fauna.clear();
        live.stream(atlas, 81);
        live.notify("Reopened survey / return to camp on foot", film.time());
        for &pos in cave.waypoints.iter().rev().skip(1) {
            walk_to(film, live, atlas, cave.name, pos).await?;
        }
        for &pos in cave.approach.iter().rev().skip(1) {
            walk_to(film, live, atlas, cave.name, pos).await?;
        }
        film.note(
            live,
            "return to camp",
            "walked back from the reopened chamber with no flight",
        )?;
        let surface = film.folder.join("cave-skyreach-surface.json");
        live.game.save(&surface)?;
        let reopened = Expedition::load(&surface)?;
        if reopened.player.flying
            || !reopened.cave_surveyed()
            || !reopened
                .player
                .position
                .abs_diff_eq(live.game.player.position, 0.00001)
        {
            return Err("the surfaced Skyreach checkpoint did not reopen at camp".into());
        }
        film.note(
            live,
            "surface checkpoint",
            "saved at camp and reopened with the cave survey intact",
        )?;
        for frame in 0..27 {
            film.frame(
                live,
                atlas,
                Movement::default(),
                (frame == 13).then_some("19-skyreach-return"),
            )
            .await?;
        }
    }
    Ok(())
}

fn aim_for_lamp(live: &mut Live, path: &[Pos], preferred_distance: f32) -> Option<Pos> {
    let center = live.game.player.yaw;
    let mut fallback = None;
    for offset in [0.0, -0.23, 0.23, -0.55, 0.55, -0.85, 0.85, -1.35, 1.35] {
        live.game.player.yaw = center + offset;
        for pitch in [-0.28, -0.33, -0.39, -0.48, -0.62, -0.80] {
            live.game.player.pitch = pitch;
            if let Some(hit) = live.hit()
                && hit.block[1] + 1 == hit.adjacent[1]
                && live.game.terrain.sample(hit.adjacent) == Block::Air
                && !live.game.player.intersects_voxel(hit.adjacent)
                && path
                    .iter()
                    .all(|&[x, _, z]| x != hit.adjacent[0] || z != hit.adjacent[2])
            {
                if hit.distance >= preferred_distance {
                    return Some(hit.adjacent);
                }
                fallback.get_or_insert((live.game.player.yaw, pitch, hit.adjacent));
            }
        }
    }
    let (yaw, pitch, lamp) = fallback?;
    live.game.player.yaw = yaw;
    live.game.player.pitch = pitch;
    Some(lamp)
}

fn chamber_view(live: &Live) -> f32 {
    let eye = live.game.player.eye();
    let terrain = &live.game.terrain;
    (0..32)
        .map(|bearing| bearing as f32 * std::f32::consts::TAU / 32.0)
        .max_by(|&a, &b| {
            let openness = |yaw: f32| {
                [-0.36, 0.0, 0.36]
                    .into_iter()
                    .map(|offset| {
                        let (x, z) = (yaw + offset).sin_cos();
                        let ray = vec3(x, 0.06, z);
                        let Some(hit) = raycast(eye, ray, 13.0, |p| terrain.sample(p)) else {
                            return 12.0;
                        };
                        let material = terrain.sample(hit.block);
                        hit.distance
                            + match material {
                                Block::Lamp | Block::Crystal | Block::Ember => 1.4,
                                _ => 0.0,
                            }
                    })
                    .sum::<f32>()
            };
            openness(a).total_cmp(&openness(b))
        })
        .unwrap_or(live.game.player.yaw)
}

fn feet(pos: Pos) -> Vec3 {
    Vec3::from_array(pos.map(|n| n as f32)) + vec3(0.5, 0.0, 0.5)
}

async fn walk_to(
    film: &mut Recording,
    live: &mut Live,
    atlas: &Atlas,
    cave: &str,
    pos: Pos,
) -> Result<()> {
    let desired = feet(pos);
    for _ in 0..38 {
        let player = &mut live.game.player;
        let offset = desired - player.position;
        if arrived(player.position, desired) {
            return Ok(());
        }
        let flat = offset.xz();
        if flat.length_squared() > 0.0144 {
            let yaw = flat.x.atan2(flat.y);
            let remaining = (yaw - player.yaw + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            player.yaw += remaining.clamp(-0.15, 0.15);
        }
        player.pitch += ((-0.09 + 0.23 * offset.y.clamp(-1.0, 1.0)) - player.pitch) * 0.17;
        let movement = movement_toward(player, desired);
        film.frame(live, atlas, movement, None).await?;
    }
    Err(format!(
        "{cave}: walking never reached {pos:?} from {:?}",
        live.game.player.position
    )
    .into())
}

fn arrived(position: Vec3, desired: Vec3) -> bool {
    position.xz().distance_squared(desired.xz()) <= 0.16_f32.powi(2)
        && (position.y - desired.y).abs() < 0.21
}

fn movement_toward(player: &Player, desired: Vec3) -> Movement {
    let offset = desired - player.position;
    let flat = offset.xz();
    let distance = flat.length();
    let (forward, right) = if distance > 0.12 {
        let (sine, cosine) = player.yaw.sin_cos();
        let axis = flat * (distance * 6.0).min(1.0) / distance;
        (axis.dot(vec2(sine, cosine)), axis.dot(vec2(-cosine, sine)))
    } else {
        (0.0, 0.0)
    };
    Movement {
        forward,
        right,
        jump: player.grounded && offset.y > 0.40,
        ..Movement::default()
    }
}
