mod art;
mod cache_ui;
mod close_save;
mod environment;
mod equipment;
mod fauna;
mod ground_fauna;
mod inventory;
mod player;
mod render;
mod review;
mod session;
mod stock_ui;
mod storage;
mod ui;
mod vitals;
mod weather_art;
mod workshop;
mod workshop_art;
mod workshop_ui;
mod world;

use std::fs;
use std::path::{Path, PathBuf};

use macroquad::Window;
use macroquad::prelude::*;

use crate::art::Atlas;
use crate::equipment::{Mining, ToolKind};
use crate::fauna::Fauna;
use crate::ground_fauna::GroundFauna;
use crate::inventory::BELT;
use crate::player::{Hit, Movement, raycast};
use crate::render::{Renderer, SceneLight};
use crate::session::{DEFAULT_SEED, Expedition};
use crate::ui::{Hud, SurveyBearing, SurveyCue};
use crate::vitals::{Exposure, VitalEvent};
use crate::weather_art::WeatherArt;
use crate::world::{Block, Pos, Realm};

const SIM_HZ: u64 = 120;
const SIM_STEP: f32 = 1.0 / SIM_HZ as f32;
const DEPARTURE_SECONDS: f32 = 0.22;
const REACH: f32 = 6.0;
const WORKSHOP_DETAIL_LIMIT: usize = 72;
const GAME_WIDTH: i32 = 1152;
const GAME_HEIGHT: i32 = 720;
const HELP: &str = "Brackenwake
  --seed NUMBER          World seed for a new expedition
  --save PATH            Read and write this expedition (default: saves/trail.json)
  --capture DIRECTORY    Record the reproducible review route in a fresh expedition
  --capture-terrain DIRECTORY
                        Record exploration, weather, and wildlife in all three realms
  --capture-kit DIRECTORY
                        Record crafting, stock transfers, tools, and building finishes
  --encoder FFMPEG       Encode the capture route to H.264 video using this executable
  --benchmark PATH      Write timings for 720 warmed frames across the three realms
  --benchmark-route PATH
                        Measure terrain streaming during travel and traversal
  --benchmark-workshop PATH
                        Measure an operating cache, runway and kiln circuit
  --benchmark-terrain PATH
                        Compare clear conditions with peak weather across the realms
  --benchmark-kit PATH  Compare bounded and descending batch crafting costs
  --help                 Print these arguments";

struct Options {
    seed: u64,
    save: PathBuf,
    capture: Option<(Capture, PathBuf)>,
    encoder: Option<PathBuf>,
    benchmark: Option<(Benchmark, PathBuf)>,
}

enum Capture {
    Expedition,
    LivingTerrain,
    FieldKit,
}

enum Benchmark {
    Warmed,
    Traversal,
    Workshop,
    LivingTerrain,
    FieldKit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    FieldKit,
    Cache(Pos),
    Trestle(Pos),
    Machine(Pos, Block),
}

fn options() -> Result<Option<Options>, String> {
    let mut args = std::env::args_os().skip(1);
    let mut options = Options {
        seed: DEFAULT_SEED,
        save: "saves/trail.json".into(),
        capture: None,
        encoder: None,
        benchmark: None,
    };
    while let Some(flag) = args.next() {
        let Some(flag) = flag.to_str() else {
            return Err("invalid argument".into());
        };
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("{flag} requires a value"))
        };
        match flag {
            "--help" | "-h" => return Ok(None),
            "--seed" => {
                options.seed = value()?
                    .to_str()
                    .and_then(|v| v.parse().ok())
                    .ok_or("seed must be an unsigned integer")?
            }
            "--save" => options.save = value()?.into(),
            "--capture" | "--capture-terrain" | "--capture-kit" => {
                if options.capture.is_some() {
                    return Err("select one capture mode".into());
                }
                let mode = match flag {
                    "--capture-terrain" => Capture::LivingTerrain,
                    "--capture-kit" => Capture::FieldKit,
                    _ => Capture::Expedition,
                };
                options.capture = Some((mode, value()?.into()));
            }
            "--encoder" => options.encoder = Some(value()?.into()),
            "--benchmark"
            | "--benchmark-route"
            | "--benchmark-workshop"
            | "--benchmark-terrain"
            | "--benchmark-kit" => {
                if options.benchmark.is_some() {
                    return Err("select one benchmarking mode".into());
                }
                let mode = match flag {
                    "--benchmark-route" => Benchmark::Traversal,
                    "--benchmark-workshop" => Benchmark::Workshop,
                    "--benchmark-terrain" => Benchmark::LivingTerrain,
                    "--benchmark-kit" => Benchmark::FieldKit,
                    _ => Benchmark::Warmed,
                };
                options.benchmark = Some((mode, value()?.into()));
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if options.capture.is_none() && options.encoder.is_some() {
        return Err("--encoder requires a capture mode".into());
    }
    if options.capture.is_some() && options.benchmark.is_some() {
        return Err("capture and benchmark modes are distinct runs".into());
    }
    Ok(Some(options))
}

fn main() {
    let options = match options() {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{HELP}");
            return;
        }
        Err(error) => {
            eprintln!("{error}\n\n{HELP}");
            std::process::exit(2);
        }
    };

    let automated = options.capture.is_some() || options.benchmark.is_some();
    let save_guard = (!automated).then(|| Expedition::lock(&options.save));
    let save_guard = match save_guard.transpose() {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("Could not lock {}: {error}", options.save.display());
            std::process::exit(1);
        }
    };
    let game = if save_guard.is_some() {
        match options.save.try_exists() {
            Ok(false) => Expedition::new(options.seed),
            Ok(true) => match Expedition::load(&options.save) {
                Ok(game) => game,
                Err(error) => {
                    eprintln!("Could not open {}: {error}", options.save.display());
                    std::process::exit(1);
                }
            },
            Err(error) => {
                eprintln!("Could not read {}: {error}", options.save.display());
                std::process::exit(1);
            }
        }
    } else {
        Expedition::new(options.seed)
    };

    let conf = Conf {
        window_title: "Brackenwake".into(),
        window_width: GAME_WIDTH,
        window_height: GAME_HEIGHT,
        high_dpi: false,
        window_resizable: !automated,
        platform: macroquad::miniquad::conf::Platform {
            swap_interval: automated.then_some(0),
            ..Default::default()
        },
        ..Default::default()
    };
    Window::from_config(
        macroquad::conf::Conf {
            miniquad_conf: conf,
            draw_call_vertex_capacity: 12_000,
            draw_call_index_capacity: 18_000,
            ..Default::default()
        },
        async move {
            let _lock = save_guard;
            run(game, options).await;
        },
    );
}

async fn run(game: Expedition, settings: Options) {
    let atlas = Atlas::new();
    let mut state = Live::new(game);
    if let Some((mode, dir)) = settings.capture {
        let encoder = settings.encoder.as_deref();
        let recording = match mode {
            Capture::Expedition => review::record(&mut state, &atlas, &dir, encoder).await,
            Capture::LivingTerrain => {
                review::record_terrain(&mut state, &atlas, &dir, encoder).await
            }
            Capture::FieldKit => review::record_kit(&mut state, &atlas, &dir, encoder).await,
        };
        if let Err(error) = recording {
            eprintln!("Capture failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    if let Some((mode, path)) = settings.benchmark {
        let report = match mode {
            Benchmark::Warmed => review::benchmark(&mut state, &atlas, &path).await,
            Benchmark::Traversal => review::benchmark_route(&mut state, &atlas, &path).await,
            Benchmark::Workshop => review::benchmark_workshop(&mut state, &atlas, &path).await,
            Benchmark::LivingTerrain => review::benchmark_terrain(&mut state, &atlas, &path).await,
            Benchmark::FieldKit => review::benchmark_kit(&path),
        };
        if let Err(error) = report {
            eprintln!("Benchmark failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    let path = settings.save;
    state.prime_view(&atlas);
    prevent_quit();
    show_mouse(true);
    let mut elapsed = 0.0;
    let mut accumulator = 0.0;
    let mut autosave = 45.0;
    let mut focused = false;
    let mut panel = None;
    let mut metrics = false;
    let mut pending_jump = false;
    let mut last_capture = false;
    let mut close_pending = false;

    loop {
        if is_quit_requested() && !close_pending {
            release_mouse();
            if save(&state.game, &path) {
                return;
            }
            close_pending = true;
            focused = false;
            pending_jump = false;
        }
        if close_pending {
            state.draw(&atlas, elapsed, false, false, false);
            match close_save::dialog() {
                close_save::Action::Retry if save(&state.game, &path) => return,
                close_save::Action::Continue => close_pending = false,
                close_save::Action::Discard => return,
                close_save::Action::Wait | close_save::Action::Retry => {}
            }
            next_frame().await;
            continue;
        }

        let delta = get_frame_time().clamp(0.0, 0.1);
        elapsed += delta;
        autosave -= delta;
        if autosave <= 0.0 || (modifier() && is_key_pressed(KeyCode::S)) {
            if save(&state.game, &path) {
                state.notify("Expedition saved", elapsed);
            } else {
                state.notify("Save failed; see terminal", elapsed);
            }
            autosave = 45.0;
        }

        let click = is_mouse_button_pressed(MouseButton::Left);
        let mut just_focused = false;
        let searching = matches!(panel, Some(Panel::FieldKit)) && ui::recipe_search_active();
        if !searching && is_key_pressed(KeyCode::Escape) {
            release_mouse();
            panel = None;
            focused = false;
            pending_jump = false;
        } else if !searching
            && (is_key_pressed(KeyCode::E) || (panel.is_some() && is_key_pressed(KeyCode::T)))
        {
            if panel.take().is_some() {
                focused = true;
                grab_mouse();
                just_focused = true;
            } else {
                panel = Some(Panel::FieldKit);
                focused = false;
                pending_jump = false;
                release_mouse();
            }
        } else if focused && is_key_pressed(KeyCode::T) {
            panel = state.inspect();
            if panel.is_some() {
                focused = false;
                pending_jump = false;
                release_mouse();
            } else {
                state.notify("Aim at a cache, trestle, or machine", elapsed);
            }
        } else if panel.is_none() && !focused && click {
            focused = true;
            just_focused = true;
            grab_mouse();
        }
        if is_key_pressed(KeyCode::F3) {
            metrics = !metrics;
        }

        if focused && !just_focused && state.departure.is_none() {
            let pixels = mouse_delta_position() * -0.5 * vec2(screen_width(), screen_height());
            state.game.player.look(pixels * 0.0025);
            pending_jump |= is_key_pressed(KeyCode::Space);
            if is_key_pressed(KeyCode::F) {
                let flying = !state.game.player.flying;
                state.game.player.flying = flying;
                state.game.player.velocity = Vec3::ZERO;
                state.notify(if flying { "Survey flight" } else { "On foot" }, elapsed);
            }
            if is_key_pressed(KeyCode::Q) {
                state.game.equipment.toggle();
                let label = state
                    .game
                    .equipment
                    .equipped()
                    .map_or("Bare hands", |(kind, _)| kind.name());
                state.notify(label, elapsed);
            }
            select_belt(&mut state.game);
        }

        let input = if focused && state.departure.is_none() {
            Movement {
                forward: axis(KeyCode::W, KeyCode::S),
                right: axis(KeyCode::D, KeyCode::A),
                jump: is_key_down(KeyCode::Space),
                descend: is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::C),
                sprint: is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift),
            }
        } else {
            Movement::default()
        };
        state.stream_interactive(&atlas);
        accumulator += delta;
        while accumulator >= SIM_STEP {
            state.tick(
                Movement {
                    jump: input.jump || pending_jump,
                    ..input
                },
                SIM_STEP,
                elapsed,
            );
            pending_jump = false;
            accumulator -= SIM_STEP;
        }

        if focused && !just_focused && state.departure.is_none() {
            if is_mouse_button_down(MouseButton::Left) {
                state.work(delta, elapsed);
            } else {
                state.mining.reset();
            }
            if is_mouse_button_pressed(MouseButton::Right) {
                state.interact(true, elapsed);
            }
            if is_key_pressed(KeyCode::R) {
                state.begin_departure(elapsed, input.sprint);
            }
        }
        if state.finish_departure(elapsed) {
            state.prime_view(&atlas);
        }

        if !focused {
            state.mining.reset();
        }
        if panel.is_some_and(|panel| !state.panel_in_range(panel)) {
            panel = None;
            state.notify("Fixture is out of reach", elapsed);
        }
        stock_ui::activate(panel);
        state.draw(
            &atlas,
            elapsed,
            focused,
            metrics,
            panel == Some(Panel::FieldKit),
        );
        if let Some(panel) = panel {
            state.draw_fixture(&atlas, panel, elapsed);
        }
        if is_key_pressed(KeyCode::F2) {
            let path = Path::new("captures");
            match fs::create_dir_all(path) {
                Ok(()) => {
                    let seconds = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default();
                    let file = path.join(format!("brackenwake-{}.png", seconds.as_millis()));
                    get_screen_data().export_png(&file.to_string_lossy());
                    last_capture = true;
                }
                Err(error) => eprintln!("Could not prepare screenshot directory: {error}"),
            }
        } else if last_capture {
            state.notify("Field photograph stored", elapsed);
            last_capture = false;
        }

        next_frame().await;
    }
}

fn save(game: &Expedition, path: &Path) -> bool {
    if let Err(error) = game.save(path) {
        eprintln!("Save to {} failed: {error}", path.display());
        return false;
    }
    true
}

fn modifier() -> bool {
    [
        KeyCode::LeftControl,
        KeyCode::RightControl,
        KeyCode::LeftSuper,
        KeyCode::RightSuper,
    ]
    .into_iter()
    .any(is_key_down)
}

fn grab_mouse() {
    set_cursor_grab(true);
    show_mouse(false);
}

fn release_mouse() {
    set_cursor_grab(false);
    show_mouse(true);
}

fn axis(positive: KeyCode, negative: KeyCode) -> f32 {
    (i32::from(is_key_down(positive)) - i32::from(is_key_down(negative))) as f32
}

fn pressed_belt_slot() -> Option<usize> {
    [
        KeyCode::Key1,
        KeyCode::Key2,
        KeyCode::Key3,
        KeyCode::Key4,
        KeyCode::Key5,
        KeyCode::Key6,
        KeyCode::Key7,
        KeyCode::Key8,
    ]
    .into_iter()
    .position(is_key_pressed)
}

fn select_belt(game: &mut Expedition) {
    if let Some(i) = pressed_belt_slot() {
        game.inventory.selected = i;
    }
    let direction = mouse_wheel().1.signum();
    if mouse_wheel().1 != 0.0 {
        game.inventory.selected =
            (game.inventory.selected as i32 - direction as i32).rem_euclid(BELT as i32) as usize;
    }
}

struct Chip {
    center: Vec3,
    velocity: Vec3,
    age: f32,
    color: Color,
}

struct Live {
    pub game: Expedition,
    renderer: Renderer,
    notice: Option<(String, f32)>,
    swing: f32,
    travel_flash: f32,
    departure: Option<(Realm, f32)>,
    stride: f32,
    chips: Vec<Chip>,
    fauna: Fauna,
    ground_fauna: GroundFauna,
    weather_art: WeatherArt,
    hurt: f32,
    mining: Mining,
    hand_tool: Option<ToolKind>,
    tool_raise: f32,
}

impl Live {
    fn new(game: Expedition) -> Self {
        let hand_tool = game.equipment.equipped().map(|(tool, _)| tool);
        Self {
            game,
            renderer: Renderer::new(),
            notice: None,
            swing: 0.0,
            travel_flash: 0.0,
            departure: None,
            stride: 0.0,
            chips: Vec::new(),
            fauna: Fauna::new(),
            ground_fauna: GroundFauna::new(),
            weather_art: WeatherArt::new(),
            hurt: 0.0,
            mining: Mining::default(),
            hand_tool,
            tool_raise: if hand_tool.is_some() { 1.0 } else { 0.0 },
        }
    }

    fn notify(&mut self, message: impl Into<String>, time: f32) {
        self.notice = Some((message.into(), time + 2.7));
    }

    fn stream(&mut self, atlas: &Atlas, budget: usize) {
        self.renderer.stream(
            &mut self.game.terrain,
            atlas,
            self.game.player.position,
            budget,
            true,
        );
    }

    fn prime_view(&mut self, atlas: &Atlas) {
        self.renderer
            .prime_view(&mut self.game.terrain, atlas, &self.game.player);
    }

    fn stream_interactive(&mut self, atlas: &Atlas) {
        self.renderer.stream(
            &mut self.game.terrain,
            atlas,
            self.game.player.position,
            2,
            false,
        );
    }

    fn tick(&mut self, input: Movement, dt: f32, time: f32) {
        let terrain = &self.game.terrain;
        let y_speed = self.game.player.velocity.y;
        self.game.player.tick(dt, input, |p| terrain.sample(p));
        self.game.player.position.y = self.game.player.position.y.min(world::MAX_Y as f32 + 96.0);
        let exposure = self.exposure(y_speed);
        if self.game.player.position.y < world::MIN_Y as f32 - 21.0 {
            self.recover(time);
        } else if let Some(event) = self.game.vitals.tick(dt, exposure) {
            self.hurt = 1.0;
            match event {
                VitalEvent::Impact => self.notify("Hard landing / rest under shelter", time),
                VitalEvent::Cinders => self.notify("Cinders / move off the seam", time),
                VitalEvent::Drowning => self.notify("Air depleted / swim upward", time),
                VitalEvent::Exhausted => self.recover(time),
            }
        }
        self.hurt = (self.hurt - 2.2 * dt).max(0.0);
        let horizontal_speed = self.game.player.velocity.xz().length();
        self.stride += dt * horizontal_speed * 2.7;
        self.swing = (self.swing - dt * 3.8).max(0.0);
        self.travel_flash = (self.travel_flash - dt * 1.1).max(0.0);
        if let Some((tool, _)) = self.game.equipment.equipped() {
            if self.hand_tool != Some(tool) {
                self.hand_tool = Some(tool);
                self.tool_raise = 0.0;
            }
            self.tool_raise = (self.tool_raise + dt * 5.2).min(1.0);
        } else {
            self.tool_raise = (self.tool_raise - dt * 6.0).max(0.0);
            if self.tool_raise == 0.0 {
                self.hand_tool = None;
            }
        }
        for chip in &mut self.chips {
            chip.age += dt;
            chip.velocity -= Vec3::Y * dt * 10.0;
            chip.center += chip.velocity * dt;
        }
        self.chips.retain(|c| c.age < 0.5);
        self.ground_fauna
            .tick(dt, self.game.player.position, &self.game.terrain);
        self.game.workshop_step();
        self.game.environment_step();
        if let Some(cave) = self.game.survey_cave() {
            self.notify(format!("{cave} surveyed"), time);
        }
    }

    fn recover(&mut self, time: f32) {
        self.game.recover();
        self.hurt = 0.0;
        self.travel_flash = 0.76;
        self.notify("Recovered at the realm's survey camp", time);
    }

    fn exposure(&self, y_speed: f32) -> Exposure {
        let player = &self.game.player;
        if player.flying {
            return Exposure {
                flying: true,
                ..Exposure::default()
            };
        }
        let terrain = &self.game.terrain;
        let [x, y, z] = player.eye().floor().as_ivec3().to_array();
        let foot = (player.position.y - 0.03).floor() as i32;
        let scorching = terrain.realm == Realm::Cinderdeep
            && [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)]
                .into_iter()
                .any(|(dx, dz)| terrain.sample([x + dx, foot, z + dz]) == Block::Ember);
        let sheltered = player.grounded
            && self.game.vitals.health() < 1.0
            && (y + 1..=y + 6).any(|above| terrain.sample([x, above, z]).opaque());
        Exposure {
            grounded: player.grounded,
            airborne_vertical_speed: y_speed,
            underwater: terrain.sample([x, y, z]).is_liquid(),
            scorching,
            sheltered,
            flying: false,
        }
    }

    fn hit(&self) -> Option<Hit> {
        let player = &self.game.player;
        raycast(player.eye(), player.direction(), REACH, |p| {
            self.game.terrain.sample(p)
        })
    }

    fn work(&mut self, dt: f32, time: f32) -> Option<Block> {
        let Some(hit) = self.hit() else {
            self.mining.reset();
            return None;
        };
        let block = self.game.terrain.sample(hit.block);
        let required = self.game.equipment.seconds_to_collect(block);
        self.mining
            .advance(hit.block, block, dt, required)
            .then(|| self.interact(false, time))
            .flatten()
    }

    fn inspect(&self) -> Option<Panel> {
        let hit = self.hit()?;
        match self.game.terrain.sample(hit.block) {
            Block::Cache => Some(Panel::Cache(hit.block)),
            Block::Trestle => Some(Panel::Trestle(hit.block)),
            block @ (Block::Runway | Block::Kiln) => Some(Panel::Machine(hit.block, block)),
            _ => None,
        }
    }

    fn panel_in_range(&self, panel: Panel) -> bool {
        let (pos, expected) = match panel {
            Panel::FieldKit => return true,
            Panel::Cache(pos) => (pos, Block::Cache),
            Panel::Trestle(pos) => (pos, Block::Trestle),
            Panel::Machine(pos, block) => (pos, block),
        };
        let center = Vec3::from_array(pos.map(|v| v as f32 + 0.5));
        center.distance_squared(self.game.player.eye()) <= (REACH + 0.6).powi(2)
            && self.game.terrain.sample(pos) == expected
    }

    fn draw_fixture(&mut self, atlas: &Atlas, panel: Panel, time: f32) {
        match panel {
            Panel::FieldKit => {}
            Panel::Cache(pos) => {
                if let Some((cache, kit)) = self.game.cache_inventory(pos) {
                    cache_ui::draw(kit, cache, atlas);
                }
            }
            Panel::Machine(pos, _) => {
                let supply = self.game.runway_supply(pos);
                if let Some((machine, kit)) = self.game.machine_inventory(pos) {
                    workshop_ui::draw(machine, kit, atlas, supply);
                }
            }
            Panel::Trestle(_) => {
                match ui::forge(&self.game.equipment, &self.game.inventory, atlas) {
                    Some(ui::TrestleAction::Fit(tool)) if self.game.forge(tool) => {
                        self.notify(format!("Fitted {}", tool.name()), time);
                    }
                    Some(ui::TrestleAction::Draw(tool)) if self.game.equipment.select(tool) => {
                        self.notify(format!("Drew {}", tool.name()), time);
                    }
                    _ => {}
                }
            }
        }
    }

    fn interact(&mut self, build: bool, time: f32) -> Option<Block> {
        let hit = self.hit()?;
        self.swing = 1.0;
        match if build {
            self.game.build(hit)
        } else {
            self.game.mine(hit)
        } {
            Ok(block) => {
                let pos = if build { hit.adjacent } else { hit.block };
                self.renderer.invalidate(pos);
                self.spray(Vec3::from_array(pos.map(|v| v as f32)) + 0.5, build);
                let broken = if build {
                    None
                } else {
                    self.game.equipment.spend_use(block)
                };
                let notice = match broken {
                    Some(tool) => format!("Collected {} / {} wore out", block.name(), tool.name()),
                    None if build => format!("Placed {}", block.name()),
                    None => format!("Collected {}", block.name()),
                };
                self.notify(notice, time);
                Some(block)
            }
            Err(message) => {
                self.notify(message, time);
                None
            }
        }
    }

    fn spray(&mut self, center: Vec3, build: bool) {
        for i in 0..14 {
            let angle = i as f32 * 2.39996;
            let reach = 0.9 + (i % 5) as f32 * 0.27;
            let hue = if build {
                color_u8!(136, 199, 171, 255)
            } else {
                color_u8!(210, 170, 114, 255)
            };
            self.chips.push(Chip {
                center: center + vec3(angle.cos(), 0.0, angle.sin()) * 0.36,
                velocity: vec3(
                    angle.cos() * reach,
                    1.8 + (i % 4) as f32 * 0.4,
                    angle.sin() * reach,
                ),
                age: 0.0,
                color: hue,
            });
        }
    }

    fn waypost_destination(&mut self, time: f32, reverse: bool) -> Option<Realm> {
        if self
            .hit()
            .is_none_or(|hit| !self.game.terrain.sample(hit.block).is_waypost())
        {
            self.notify("Aim at a Waypost to travel", time);
            return None;
        }
        let current = Realm::ALL
            .iter()
            .position(|&realm| realm == self.game.terrain.realm)
            .unwrap();
        let stride = if reverse { Realm::ALL.len() - 1 } else { 1 };
        Some(Realm::ALL[(current + stride) % Realm::ALL.len()])
    }

    fn begin_departure(&mut self, time: f32, reverse: bool) -> bool {
        let Some(realm) = self.waypost_destination(time, reverse) else {
            return false;
        };
        self.departure = Some((realm, time));
        self.mining.reset();
        self.notify(format!("Crossing to {}", realm.name()), time);
        true
    }

    fn finish_departure(&mut self, time: f32) -> bool {
        let Some((realm, _)) = self
            .departure
            .filter(|&(_, start)| time - start >= DEPARTURE_SECONDS)
        else {
            return false;
        };
        self.arrive(realm, time);
        true
    }

    fn survey_bearing(&self) -> Option<SurveyBearing> {
        let cave = self.game.terrain.cave_route()?;
        let center = |p: Pos| Vec3::from_array(p.map(|n| n as f32)) + vec3(0.5, 0.0, 0.5);
        let location = self.game.player.position;
        let entrance = center(cave.entrance);
        let surveyed = self.game.cave_surveyed();
        let mut target = entrance;
        let mut cue = surveyed.then_some(SurveyCue::Surveyed);
        if location.z < entrance.z - 0.35
            && let Some((index, nearest)) =
                cave.waypoints.iter().enumerate().min_by(|(_, a), (_, b)| {
                    location
                        .distance_squared(center(**a))
                        .total_cmp(&location.distance_squared(center(**b)))
                })
            && location.distance_squared(center(*nearest)) < 2.4_f32.powi(2)
        {
            let next = if surveyed {
                cue = Some(SurveyCue::Exit);
                index.saturating_sub(1)
            } else {
                cue = Some(SurveyCue::Descend);
                (index + 1).min(cave.waypoints.len() - 1)
            };
            target = center(cave.waypoints[next]);
        }
        let offset = target - location;
        let distance = offset.length();
        if distance > 92.0 {
            return None;
        }
        let heading = if offset.xz().length_squared() > 0.01 {
            -offset.x.atan2(offset.z).to_degrees()
        } else {
            -self.game.player.yaw.to_degrees()
        };
        Some(SurveyBearing {
            name: cave.name,
            heading,
            distance: distance.round() as u32,
            cue,
        })
    }

    fn arrive(&mut self, realm: Realm, time: f32) {
        self.departure = None;
        self.game.travel(realm);
        self.renderer.clear();
        self.chips.clear();
        self.fauna.clear();
        self.ground_fauna.clear();
        self.mining.reset();
        self.travel_flash = 1.0;
        self.notify(format!("Reached {}", realm.name()), time);
    }

    fn draw(&mut self, atlas: &Atlas, now: f32, focus: bool, metrics: bool, kit: bool) {
        let bob =
            if self.game.player.grounded && self.game.player.velocity.xz().length_squared() > 0.5 {
                self.stride.sin() * 0.023
            } else {
                0.0
            };
        let realm = self.game.terrain.realm;
        let hit = if focus { self.hit() } else { None };
        let weather = self.game.weather();
        let carried_lamp = self
            .game
            .inventory
            .selected()
            .is_some_and(|stack| stack.block == Block::Lamp);
        let (frustum, ambient) = self.renderer.draw(
            &self.game.player,
            realm,
            SceneLight {
                daylight: self.game.light(),
                weather,
                carried_lamp,
            },
            now,
            bob,
        );
        let eye = self.game.player.eye();
        let local_light = |point: Vec3| {
            let terrain = self.renderer.ambient_at(point, ambient);
            if carried_lamp {
                terrain.max(render::carried_lamp_light(point.distance(eye)))
            } else {
                terrain
            }
        };
        self.fauna
            .tick(now, self.game.player.position, &self.game.terrain);
        self.fauna.draw(now, local_light);
        self.ground_fauna.draw(local_light);
        let phase = self.game.workshop_phase();
        let coords = self.game.player.position.floor().as_ivec3().to_array();
        let mut fixtures: Vec<_> = self
            .game
            .nearby_machines(coords, 27)
            .filter(|(pos, _)| frustum.fixture(**pos) && self.renderer.has_current_mesh(**pos))
            .collect();
        if fixtures.len() > WORKSHOP_DETAIL_LIMIT {
            let eye = self.game.player.eye();
            fixtures.select_nth_unstable_by_key(WORKSHOP_DETAIL_LIMIT, |(pos, _)| {
                let center = Vec3::from_array(pos.map(|n| n as f32 + 0.5));
                let distance = center.distance_squared(eye).to_bits();
                (hit.is_none_or(|hit| hit.block != **pos), distance, **pos)
            });
            fixtures.truncate(WORKSHOP_DETAIL_LIMIT);
        }
        for (&pos, machine) in fixtures {
            let light_position = Vec3::from_array(pos.map(|n| n as f32)) + vec3(0.5, 1.02, 0.5);
            workshop_art::draw(pos, machine, now, phase, atlas, local_light(light_position));
        }
        if let Some(hit) = hit {
            Renderer::outline(hit.block, now);
        }
        for chip in &self.chips {
            let size = (0.5 - chip.age) * 0.18;
            draw_cube(
                chip.center,
                Vec3::splat(size),
                None,
                render::tint(chip.color, local_light(chip.center)),
            );
        }
        self.weather_art
            .draw(weather, &self.game.player, &self.game.terrain);
        set_default_camera();
        let eye = self.game.player.eye().floor().as_ivec3().to_array();
        if self.game.terrain.sample(eye).is_liquid() {
            draw_rectangle(
                0.0,
                0.0,
                screen_width(),
                screen_height(),
                Color::new(0.018, 0.24, 0.34, 0.43),
            );
        }
        if self.hurt > 0.0 {
            draw_rectangle(
                0.0,
                0.0,
                screen_width(),
                screen_height(),
                Color::new(0.68, 0.19, 0.16, 0.26 * self.hurt),
            );
        }
        if self.travel_flash > 0.0 {
            let fade = self.travel_flash.powi(3) * 0.73;
            draw_rectangle(
                0.0,
                0.0,
                screen_width(),
                screen_height(),
                Color::new(0.87, 0.76, 0.53, fade),
            );
        }
        if let Some((_, start)) = self.departure {
            let progress = ((now - start) / DEPARTURE_SECONDS).clamp(0.0, 1.0);
            let viewport = vec2(screen_width(), screen_height());
            draw_rectangle(
                0.0,
                0.0,
                viewport.x,
                viewport.y,
                Color::new(0.49, 0.72, 0.64, progress.powi(2) * 0.44),
            );
            let center = viewport * 0.5;
            let radius = viewport.y * (0.03 + 0.15 * progress);
            let points =
                [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|axis| center + axis * radius);
            let ink = Color::new(0.79, 0.93, 0.81, (1.0 - progress * 0.5) * 0.74);
            for i in 0..points.len() {
                let [a, b] = [points[i], points[(i + 1) % points.len()]];
                draw_line(a.x, a.y, b.x, b.y, 2.0, ink);
            }
        }
        if focus && !kit {
            self.hand(atlas, bob);
        }
        let player = &self.game.player;
        ui::hud(
            Hud {
                realm,
                yaw: player.yaw,
                position: player.position,
                target: hit.map(|hit| self.game.terrain.sample(hit.block)),
                focus,
                notice: self
                    .notice
                    .as_ref()
                    .filter(|(_, deadline)| now <= *deadline)
                    .map(|(message, _)| message.as_str()),
                flying: player.flying,
                fps: metrics.then(get_fps),
                health: self.game.vitals.health(),
                breath: self.game.vitals.breath(),
                equipment: &self.game.equipment,
                survey: self.survey_bearing(),
            },
            &self.game.inventory,
            atlas,
        );

        let worked = self.mining.fraction();
        if focus && worked > 0.0 {
            let at = vec2(screen_width() * 0.5 - 36.0, screen_height() * 0.5 + 74.0);
            draw_rectangle(at.x - 1.0, at.y, 74.0, 5.0, color_u8!(21, 33, 25, 255));
            draw_rectangle(
                at.x,
                at.y + 1.0,
                72.0 * worked,
                3.0,
                color_u8!(232, 173, 103, 255),
            );
        }
        if metrics && !kit {
            let text = format!(
                "{} regions / {} resident",
                self.renderer.chunk_count(),
                self.game.terrain.chunks.len()
            );
            let text = if let Some(hit) = hit {
                format!("{text} / target {:.1} m", hit.distance)
            } else {
                text
            };
            let w = measure_text(&text, None, 15, 1.0).width;
            draw_text(
                &text,
                screen_width() - w - 24.0,
                131.0,
                15.0,
                color_u8!(247, 235, 206, 255),
            );
        }
        if kit {
            if let Some(message) = ui::field_kit(&mut self.game.inventory, atlas) {
                self.notify(message, now);
            }
        } else {
            ui::blur_recipe_search();
        }
    }

    fn hand(&self, atlas: &Atlas, bob: f32) {
        let selected = self.game.inventory.selected();
        let tool = self.hand_tool;
        if selected.is_none() && tool.is_none() {
            return;
        }
        let unit = (screen_height() / 720.0).min(1.3);
        let mining = self.mining.fraction();
        let work = if mining <= 0.0 {
            0.0
        } else if tool == Some(ToolKind::KilnChisel) {
            let strike = 1.0 - (2.0 * mining - 1.0).abs();
            0.14 + 0.58 * strike.powi(2)
        } else {
            0.34 + 0.2 * (mining * 19.0).sin()
        };
        let swing = (self.swing * std::f32::consts::PI).sin() + work;
        let shoulder = vec2(screen_width() * 0.86, screen_height() - 13.0 * unit);
        let lowered = if tool.is_some() {
            176.0 * (1.0 - self.tool_raise).powi(2)
        } else {
            0.0
        };
        let grip = shoulder
            + vec2(
                -26.0 - 92.0 * swing,
                -127.0 - 89.0 * swing + bob * 75.0 + lowered,
            ) * unit;
        let end = shoulder + vec2(41.0, 4.0) * unit;
        let wrist = grip + vec2(2.0, 19.0) * unit;
        draw_triangle(
            wrist + vec2(-19.0, 0.0) * unit,
            end + vec2(-29.0, 0.0) * unit,
            end + vec2(33.0, 0.0) * unit,
            color_u8!(62, 70, 50, 255),
        );
        draw_triangle(
            wrist + vec2(-19.0, 0.0) * unit,
            end + vec2(33.0, 0.0) * unit,
            wrist + vec2(23.0, 4.0) * unit,
            color_u8!(98, 102, 69, 255),
        );
        draw_line(
            wrist.x - 19.0 * unit,
            wrist.y,
            wrist.x + 23.0 * unit,
            wrist.y + 4.0 * unit,
            4.0 * unit,
            color_u8!(193, 148, 87, 255),
        );
        if let Some(tool) = tool {
            let angle = if tool == ToolKind::KilnChisel {
                -0.22
            } else {
                0.0
            };
            ui::tool_shape(tool, grip, unit * 74.0, angle - swing * 0.61);
        } else if let Some(stack) = selected {
            held_block(atlas, stack.block, grip, unit, swing);
        }
    }
}

fn held_block(atlas: &Atlas, block: Block, grip: Vec2, unit: f32, swing: f32) {
    // A small isometric projection gives the held material volume at any window size.
    let rotation = Mat2::from_angle(-0.15 - swing * 0.63);
    let at = |x, y| (grip + rotation * vec2(x, y) * unit).extend(0.0);
    let parts = [
        (
            [at(-30., -11.), at(0., 4.), at(0., 39.), at(-30., 23.)],
            [0, 0, -1],
            0.79,
        ),
        (
            [at(0., 4.), at(29., -13.), at(29., 21.), at(0., 39.)],
            [1, 0, 0],
            0.60,
        ),
        (
            [at(0., -26.), at(29., -13.), at(0., 4.), at(-30., -11.)],
            [0, 1, 0],
            1.0,
        ),
    ];
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(12),
        indices: Vec::with_capacity(18),
        texture: Some(atlas.texture.clone()),
    };
    for (corners, normal, shade) in parts {
        let start = mesh.vertices.len() as u16;
        let uv = Atlas::face_uv(block, normal);
        mesh.vertices.extend(
            corners
                .into_iter()
                .zip(uv)
                .map(|(point, uv)| Vertex::new2(point, uv, Color::new(shade, shade, shade, 1.0))),
        );
        mesh.indices
            .extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }
    draw_mesh(&mesh);
}
