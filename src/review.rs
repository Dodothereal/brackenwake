use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

use macroquad::prelude::*;

use crate::art::Atlas;
use crate::inventory::{BELT, RECIPES};
use crate::player::Movement;
use crate::world::{self, Block, Pos, Realm};
use crate::{Live, SIM_STEP};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const FPS: usize = 20;
const FRAMES: usize = 360;
const MARKS: &[(usize, &str)] = &[
    (3, "01-lowlands"),
    (70, "02-construction"),
    (98, "03-field-kit"),
    (154, "04-cinderdeep"),
    (223, "05-skyreach"),
    (255, "06-round-trip"),
    (291, "07-underwater"),
    (349, "08-back-ashore"),
];

pub async fn record(
    live: &mut Live,
    atlas: &Atlas,
    dir: &Path,
    encoder: Option<&Path>,
) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut trace = BufWriter::new(File::create(dir.join("route.csv"))?);
    writeln!(trace, "frame,realm,action,result")?;
    let mut encoder = encoder
        .map(|path| Encoder::new(path, &dir.join("expedition.mp4")))
        .transpose()?;

    let mut return_view = None;
    for frame in 0..FRAMES {
        let now = frame as f32 / FPS as f32;
        let problem = |why: &str| format!("frame {frame}: {why}");
        match frame {
            0 => {
                live.stream(atlas, 81);
                live.notify(
                    "Survey route / seed ".to_owned() + &live.game.terrain.seed.to_string(),
                    now,
                );
            }
            32 => {
                find_log(live).ok_or_else(|| problem("no reachable log found in the worksite"))?;
                log(
                    &mut trace,
                    live,
                    frame,
                    "cut to nearby worksite",
                    "log in reach",
                )?;
            }
            39 => {
                if live.interact(false, now) != Some(Block::Log) {
                    return Err(problem("expected to gather a log").into());
                }
                log(
                    &mut trace,
                    live,
                    frame,
                    "mine",
                    "collected log via normal raycast",
                )?;
            }
            57 => {
                aim_at_ground(live, false)
                    .ok_or_else(|| problem("did not find a buildable ground face"))?;
            }
            65 => {
                if live.interact(true, now) != Some(Block::Boards) {
                    return Err(problem("expected to place a board").into());
                }
                log(
                    &mut trace,
                    live,
                    frame,
                    "place",
                    "spent one board via normal raycast",
                )?;
            }
            90 => {
                let recipe = RECIPES
                    .iter()
                    .find(|r| r.output.block == Block::Gate)
                    .ok_or("missing waypost recipe")?;
                if !live.game.inventory.craft(recipe) {
                    return Err(problem("could not craft a waypost").into());
                }
                log(
                    &mut trace,
                    live,
                    frame,
                    "craft",
                    "waypost assembled from field supplies",
                )?;
            }
            118 => {
                let selected = live.game.inventory.slots[..BELT]
                    .iter()
                    .position(|s| s.is_some_and(|s| s.block == Block::Gate))
                    .ok_or_else(|| problem("waypost is outside the belt"))?;
                live.game.inventory.selected = selected;
                aim_at_ground(live, true)
                    .ok_or_else(|| problem("could not aim at an empty waypost site"))?;
                if live.interact(true, now) != Some(Block::Gate) {
                    return Err(problem("waypost placement failed").into());
                }
                log(&mut trace, live, frame, "place", "placed crafted waypost")?;
            }
            130 | 198 | 239 => {
                aim_at_marker(live).ok_or_else(|| problem("waypost is not in reach"))?;
                if !live.travel(now, false) {
                    return Err(problem("waypost transition failed").into());
                }
                live.stream(atlas, 81);
                live.game.inventory.selected = 0;
                log(
                    &mut trace,
                    live,
                    frame,
                    "travel",
                    "waypost activation via normal raycast",
                )?;
            }
            260 => {
                let player = &live.game.player;
                return_view = Some((player.position, player.yaw, player.pitch));
                dive_site(live)
                    .ok_or_else(|| problem("water at least two blocks deep was not located"))?;
                log(
                    &mut trace,
                    live,
                    frame,
                    "cut to lake",
                    "breathing point placed under water",
                )?;
                live.notify("Lake transect", now);
            }
            300 => {
                if live.game.vitals.breath() >= 0.98 {
                    return Err(
                        problem("expected the underwater breath reserve to decrease").into(),
                    );
                }
                log(
                    &mut trace,
                    live,
                    frame,
                    "dive",
                    "breathing reserve decreased while submerged",
                )?;
            }
            338 => {
                let (position, yaw, pitch) = return_view.take().ok_or("missing return view")?;
                let player = &mut live.game.player;
                player.position = position;
                player.yaw = yaw;
                player.pitch = pitch;
                player.velocity = Vec3::ZERO;
                log(
                    &mut trace,
                    live,
                    frame,
                    "cut to dry camp",
                    "breathing reserve is replenishing",
                )?;
            }
            355 => {
                if live.game.vitals.breath() < 0.99 {
                    return Err(problem(
                        "expected the air reserve to recover after leaving the lake",
                    )
                    .into());
                }
                log(
                    &mut trace,
                    live,
                    frame,
                    "breathe",
                    "breathing reserve recovered above water",
                )?;
            }
            _ => {}
        }

        let movement = match frame {
            12..=26 => Movement {
                forward: 0.64,
                ..Movement::default()
            },
            153..=166 => Movement {
                right: 0.34,
                forward: 0.20,
                ..Movement::default()
            },
            167..=180 => Movement {
                right: -0.34,
                forward: -0.20,
                ..Movement::default()
            },
            304..=336 => Movement {
                jump: true,
                ..Movement::default()
            },
            212..=230 => Movement {
                right: -0.22,
                ..Movement::default()
            },
            _ => Movement::default(),
        };
        match frame {
            1..=31 => live.game.player.yaw += 0.016,
            143..=182 => live.game.player.yaw -= 0.012,
            209..=231 => live.game.player.yaw += 0.023,
            _ => {}
        }
        for _ in 0..6 {
            live.tick(movement, SIM_STEP, now);
        }
        live.stream(atlas, 4);
        live.draw(
            atlas,
            now,
            !(85..112).contains(&frame),
            false,
            (85..112).contains(&frame),
        );

        let mark = MARKS.iter().find(|&&(number, _)| number == frame);
        if mark.is_some() || encoder.is_some() {
            let snapshot = get_screen_data();
            if let Some((_, name)) = mark {
                snapshot.export_png(&dir.join(format!("{name}.png")).to_string_lossy());
            }
            if let Some(encoder) = &mut encoder {
                encoder.frame(&snapshot)?;
            }
        }
        next_frame().await;
    }

    live.game.save(&dir.join("round-trip.json"))?;
    writeln!(
        trace,
        "{FRAMES},{},save,saved completed expedition",
        live.game.terrain.realm.name()
    )?;
    trace.flush()?;
    if let Some(encoder) = encoder {
        encoder.finish()?;
    }
    println!("Recorded {FRAMES} frames in {}", dir.display());
    Ok(())
}

fn log(
    trace: &mut impl Write,
    live: &Live,
    frame: usize,
    action: &str,
    result: &str,
) -> std::io::Result<()> {
    writeln!(
        trace,
        "{frame},{},{action},{result}",
        live.game.terrain.realm.name()
    )
}

fn aim(live: &mut Live, point: Vec3) {
    let v = point - live.game.player.eye();
    live.game.player.yaw = v.x.atan2(v.z);
    live.game.player.pitch = v.y.atan2(v.xz().length());
}

fn center(p: Pos) -> Vec3 {
    Vec3::from_array(p.map(|v| v as f32)) + 0.5
}

fn find_log(live: &mut Live) -> Option<()> {
    let original = live.game.player.position;
    let spawn = world::spawn(live.game.terrain.seed, live.game.terrain.realm);
    for r in 1..=36_i32 {
        for x in -r..=r {
            for z in -r..=r {
                if x.abs().max(z.abs()) != r {
                    continue;
                }
                let [wx, wz] = [spawn[0] + x, spawn[2] + z];
                for y in (world::MIN_Y..world::MAX_Y).rev() {
                    let p = [wx, y, wz];
                    if live.game.terrain.sample(p) != Block::Log {
                        continue;
                    }
                    for (dx, dz) in [(0, 3), (3, 0), (0, -3), (-3, 0)] {
                        for h in y - 4..=y + 3 {
                            if !live.game.terrain.sample([wx + dx, h - 1, wz + dz]).solid()
                                || live.game.terrain.sample([wx + dx, h, wz + dz]) != Block::Air
                                || live.game.terrain.sample([wx + dx, h + 1, wz + dz]) != Block::Air
                            {
                                continue;
                            }
                            live.game.player.position =
                                center([wx + dx, h, wz + dz]) - Vec3::Y * 0.5;
                            live.game.player.velocity = Vec3::ZERO;
                            aim(live, center(p));
                            if live.hit().is_some_and(|hit| {
                                live.game.terrain.sample(hit.block) == Block::Log
                            }) {
                                return Some(());
                            }
                        }
                    }
                }
            }
        }
    }
    live.game.player.position = original;
    None
}

fn dive_site(live: &mut Live) -> Option<()> {
    let terrain = &live.game.terrain;
    let [x, _, z] = world::spawn(terrain.seed, terrain.realm);
    for r in 1..=34_i32 {
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs().max(dz.abs()) != r {
                    continue;
                }
                let [wx, wz] = [x + dx, z + dz];
                let surface = (world::MIN_Y + 2..world::MAX_Y - 1).rev().find(|&y| {
                    terrain.sample([wx, y, wz]) == Block::Water
                        && terrain.sample([wx, y - 1, wz]) == Block::Water
                        && terrain.sample([wx, y - 2, wz]) == Block::Water
                        && terrain.sample([wx, y + 1, wz]) == Block::Air
                });
                if let Some(y) = surface {
                    let player = &mut live.game.player;
                    player.position = vec3(wx as f32 + 0.5, y as f32 - 1.6, wz as f32 + 0.5);
                    player.yaw = 0.32;
                    player.pitch = -0.10;
                    player.velocity = Vec3::ZERO;
                    player.grounded = false;
                    return Some(());
                }
            }
        }
    }
    None
}

fn aim_at_ground(live: &mut Live, waypost: bool) -> Option<()> {
    let original = live.game.player.yaw;
    for offset in if waypost {
        [0.8, 1.45, -1.45, 2.2, 0.0, -0.7]
    } else {
        [0.0, 0.6, -0.6, 1.45, -1.45, 2.2]
    } {
        live.game.player.yaw = original + offset;
        for pitch in [-0.46, -0.57, -0.72, -0.86] {
            live.game.player.pitch = pitch;
            if let Some(hit) = live.hit()
                && hit.block[1] + 1 == hit.adjacent[1]
                && live.game.terrain.sample(hit.adjacent) == Block::Air
                && !live.game.player.intersects_voxel(hit.adjacent)
            {
                return Some(());
            }
        }
    }
    None
}

fn aim_at_marker(live: &mut Live) -> Option<()> {
    let p = live.game.player.position.floor().as_ivec3().to_array();
    for x in -4..=4 {
        for z in -4..=4 {
            for y in -3..=3 {
                let target = [p[0] + x, p[1] + y, p[2] + z];
                if live.game.terrain.sample(target).is_waypost() {
                    aim(live, center(target));
                    if live.hit().is_some_and(|hit| hit.block == target) {
                        return Some(());
                    }
                }
            }
        }
    }
    None
}

struct Encoder {
    child: Child,
    pipe: Option<ChildStdin>,
}

impl Encoder {
    fn new(command: &Path, output: &Path) -> Result<Self> {
        let size = format!("{}x{}", screen_width() as u32, screen_height() as u32);
        let mut child = Command::new(command)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgba",
                "-video_size",
                &size,
                "-framerate",
                &FPS.to_string(),
                "-i",
                "pipe:0",
                "-vf",
                "vflip",
                "-c:v",
                "libx264",
                "-preset",
                "fast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .arg(output)
            .stdin(Stdio::piped())
            .spawn()?;
        let pipe = child.stdin.take().ok_or("could not open encoder input")?;
        Ok(Self {
            child,
            pipe: Some(pipe),
        })
    }

    fn frame(&mut self, image: &Image) -> Result<()> {
        self.pipe
            .as_mut()
            .expect("encoder is open")
            .write_all(&image.bytes)?;
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        drop(self.pipe.take());
        let status = self.child.wait()?;
        if !status.success() {
            return Err(format!("video encoder failed with {status}").into());
        }
        Ok(())
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if self.pipe.take().is_some() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub async fn benchmark(live: &mut Live, atlas: &Atlas, path: &Path) -> Result<()> {
    use std::time::Instant;

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut trace = BufWriter::new(File::create(path)?);
    writeln!(trace, "realm,frame,frame_ms,submit_ms")?;
    for realm in Realm::ALL {
        live.arrive(realm, 0.0);
        live.travel_flash = 0.0;
        live.stream(atlas, 81);
        for frame in 0..270 {
            let time = (frame + 1) as f32 * (1.0 / 60.0);
            live.game.player.yaw = (time * 0.88).sin() * 0.61;
            let start = Instant::now();
            live.draw(atlas, time, true, false, false);
            unsafe { get_internal_gl() }.flush();
            let submit_ms = start.elapsed().as_secs_f64() * 1_000.0;
            next_frame().await;
            if frame >= 30 {
                let frame_ms = f64::from(get_frame_time()) * 1_000.0;
                writeln!(
                    trace,
                    "{},{},{frame_ms:.5},{submit_ms:.5}",
                    realm.name(),
                    frame - 30
                )?;
            }
        }
    }
    trace.flush()?;
    println!("Recorded 720 warmed frames in {}", path.display());
    Ok(())
}
