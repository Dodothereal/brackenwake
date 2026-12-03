mod trestle;

pub use trestle::{TrestleAction, forge, tool_shape};

use crate::stock_ui::{self, Action};

use std::cell::{Cell, RefCell};

use macroquad::prelude::*;

use crate::art::Atlas;
use crate::equipment::{Equipment, ToolKind};
use crate::inventory::{
    BELT, CraftAvailability, Inventory, RECIPES, Recipe, SLOTS, Stack, can_spread_into,
};
use crate::world::{Block, Realm};

const CYPRESS: Color = Color::new(0.054, 0.091, 0.079, 0.97);
const SPRUCE: Color = Color::new(0.091, 0.146, 0.126, 1.0);
const WELL: Color = Color::new(0.042, 0.074, 0.063, 0.95);
const SHADOW: Color = Color::new(0.018, 0.031, 0.026, 0.82);
const PARCHMENT: Color = Color::new(0.96, 0.91, 0.79, 1.0);
const MUTED: Color = Color::new(0.68, 0.74, 0.65, 1.0);
const AMBER: Color = Color::new(0.94, 0.69, 0.37, 1.0);
const BRASS: Color = Color::new(0.43, 0.37, 0.24, 1.0);
const TEAL: Color = Color::new(0.46, 0.84, 0.77, 1.0);
const RULE: Color = Color::new(0.24, 0.34, 0.29, 1.0);
const EQUIPPED: Color = Color::new(0.21, 0.18, 0.12, 1.0);

#[derive(Clone, Copy)]
pub struct SurveyBearing {
    pub name: &'static str,
    pub heading: f32,
    pub distance: u32,
    pub cue: Option<SurveyCue>,
}

#[derive(Clone, Copy)]
pub enum SurveyCue {
    Surveyed,
    Descend,
    Exit,
}

impl SurveyCue {
    fn label(self, bearing: f32, distance: u32) -> &'static str {
        if matches!(self, Self::Descend | Self::Exit) && distance <= 3 {
            if bearing.abs() >= 155.0 {
                return "TURN BACK";
            }
            if bearing > 52.0 {
                return "TURN RIGHT";
            }
            if bearing < -52.0 {
                return "TURN LEFT";
            }
        }
        match self {
            Self::Surveyed => "SURVEYED",
            Self::Descend => "DESCEND",
            Self::Exit => "EXIT",
        }
    }
}

pub struct Hud<'a> {
    pub realm: Realm,
    pub yaw: f32,
    pub position: Vec3,
    pub target: Option<Block>,
    pub focus: bool,
    pub notice: Option<&'a str>,
    pub flying: bool,
    pub fps: Option<i32>,
    pub health: f32,
    pub breath: f32,
    pub equipment: &'a Equipment,
    pub survey: Option<SurveyBearing>,
}

// Draw and hit-test in the same logical coordinates at every window size.
#[derive(Clone, Copy)]
struct Canvas {
    origin: Vec2,
    scale: f32,
}

impl Canvas {
    fn point(self, x: f32, y: f32) -> Vec2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn sub(self, x: f32, y: f32) -> Self {
        Self {
            origin: self.point(x, y),
            ..self
        }
    }

    fn rect(self, r: Rect, color: Color) {
        let p = self.point(r.x, r.y);
        draw_rectangle(p.x, p.y, r.w * self.scale, r.h * self.scale, color);
    }

    fn outline(self, r: Rect, color: Color) {
        let p = self.point(r.x, r.y);
        draw_rectangle_lines(
            p.x,
            p.y,
            r.w * self.scale,
            r.h * self.scale,
            (2.0 * self.scale).max(2.0),
            color,
        );
    }

    fn line(self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color) {
        let a = self.point(x1, y1);
        let b = self.point(x2, y2);
        draw_line(a.x, a.y, b.x, b.y, self.scale.max(1.0), color);
    }

    fn diamond(self, x: f32, y: f32, radius: f32, color: Color) {
        let top = self.point(x, y - radius);
        let right = self.point(x + radius, y);
        let bottom = self.point(x, y + radius);
        let left = self.point(x - radius, y);
        draw_triangle(top, left, bottom, color);
        draw_triangle(top, bottom, right, color);
    }

    fn text(self, value: &str, x: f32, y: f32, size: u16, color: Color) {
        self.text_scaled(value, x, y, size, self.scale, color);
    }

    fn text_scaled(self, value: &str, x: f32, y: f32, size: u16, scale: f32, color: Color) {
        let p = self.point(x, y);
        let (font_size, font_scale) = type_size(size);
        draw_text_ex(
            value,
            p.x,
            p.y,
            TextParams {
                font_size,
                font_scale: font_scale * scale,
                color,
                ..Default::default()
            },
        );
    }

    fn fit(self, value: &str, x: f32, y: f32, size: u16, max_width: f32, color: Color) {
        let scale = self.scale * (max_width / text_width(value, size).max(1.0)).min(1.0);
        self.text_scaled(value, x, y, size, scale, color);
    }

    fn right(self, value: &str, x: f32, y: f32, size: u16, color: Color) {
        self.text(value, x - text_width(value, size), y, size, color);
    }

    fn center(self, value: &str, x: f32, y: f32, size: u16, color: Color) {
        self.text(value, x - text_width(value, size) * 0.5, y, size, color);
    }

    fn icon(self, atlas: &Atlas, block: Block, x: f32, y: f32, size: f32) {
        atlas.icon(block, self.point(x, y), size * self.scale);
    }

    fn plate(self, r: Rect) {
        self.rect(Rect::new(r.x + 3.0, r.y + 5.0, r.w, r.h), SHADOW);
        self.rect(r, CYPRESS);
        self.outline(r, BRASS);
        self.line(r.x, r.y, r.x + 24.0, r.y, AMBER);
        self.line(r.x, r.y, r.x, r.y + 9.0, AMBER);
        self.line(r.x + r.w - 24.0, r.y + r.h, r.x + r.w, r.y + r.h, AMBER);
        self.line(r.x + r.w, r.y + r.h - 9.0, r.x + r.w, r.y + r.h, AMBER);
    }
}

fn text_width(value: &str, size: u16) -> f32 {
    let (font_size, font_scale) = type_size(size);
    measure_text(value, None, font_size, font_scale).width
}

fn type_size(size: u16) -> (u16, f32) {
    let raster_size = if size < 24 { 18 } else { 36 };
    (raster_size, f32::from(size) / f32::from(raster_size))
}

fn prepare_text() {
    thread_local! {
        static PREPARED_DPI: Cell<f32> = const { Cell::new(0.0) };
    }
    let dpi = screen_dpi_scale();
    if PREPARED_DPI.replace(dpi) != dpi {
        // Growing Macroquad's font atlas can invalidate text already queued for this frame.
        const UI_GLYPHS: &str =
            " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+-/\\[].,;:!?'°";
        for size in [18, 36] {
            measure_text(UI_GLYPHS, None, size, 1.0);
        }
    }
}

fn key(c: Canvas, x: f32, y: f32, value: &str) -> f32 {
    let width = (text_width(value, 13) + 12.0).max(23.0);
    let box_rect = Rect::new(x, y, width, 19.0);
    c.rect(box_rect, WELL);
    c.outline(box_rect, BRASS);
    c.center(value, x + width * 0.5, y + 14.0, 13, AMBER);
    width
}

fn shortcut(c: Canvas, x: f32, y: f32, control: &str, label: &str) -> f32 {
    let label_x = x + key(c, x, y, control) + 7.0;
    c.text(label, label_x, y + 14.0, 15, MUTED);
    label_x + text_width(label, 15)
}

fn realm_ink(realm: Realm) -> (Color, &'static str) {
    match realm {
        Realm::Lowlands => (TEAL, "/\\"),
        Realm::Cinderdeep => (AMBER, "::"),
        Realm::Skyreach => (Color::new(0.81, 0.75, 0.98, 1.0), "+"),
    }
}

fn draw_navigation(c: Canvas, realm: Realm, yaw: f32, survey: Option<SurveyBearing>) {
    const DIRECTIONS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let (ink, mark) = realm_ink(realm);
    let height = if survey.is_some() { 154.0 } else { 126.0 };
    c.plate(Rect::new(0.0, 0.0, 324.0, height));
    c.line(38.0, 16.0, 56.0, 34.0, BRASS);
    c.line(56.0, 34.0, 38.0, 52.0, BRASS);
    c.line(38.0, 52.0, 20.0, 34.0, BRASS);
    c.line(20.0, 34.0, 38.0, 16.0, BRASS);
    c.center(mark, 38.0, 39.0, 16, ink);
    c.text("BRACKENWAKE", 70.0, 39.0, 34, PARCHMENT);
    c.fit(realm.name(), 71.0, 59.0, 16, 167.0, ink);

    // At zero yaw the player faces +Z. Turning right decreases yaw.
    let bearing = (-yaw.to_degrees()).rem_euclid(360.0);
    let degrees = (bearing.round() as i32).rem_euclid(360);
    c.right(&format!("{degrees:03}°"), 307.0, 59.0, 19, AMBER);

    c.rect(Rect::new(12.0, 72.0, 300.0, 43.0), WELL);
    c.line(17.0, 93.0, 307.0, 93.0, BRASS);
    let first_tick = (bearing / 5.0).floor() as i32 * 5 - 45;
    for tick in (first_tick..=first_tick + 100).step_by(5) {
        let x = 162.0 + (tick as f32 - bearing) * 3.0;
        if !(18.0..=306.0).contains(&x) {
            continue;
        }
        let degrees = tick.rem_euclid(360);
        let height = if degrees % 45 == 0 {
            14.0
        } else if degrees % 15 == 0 {
            9.0
        } else {
            4.0
        };
        let ink = if degrees % 15 == 0 { AMBER } else { BRASS };
        c.line(x, 93.0 - height, x, 93.0, ink);
        if degrees % 45 == 0 && (26.0..=298.0).contains(&x) {
            c.center(DIRECTIONS[(degrees / 45) as usize], x, 109.0, 14, MUTED);
        }
    }
    c.diamond(162.0, 74.0, 4.0, TEAL);
    c.line(162.0, 76.0, 162.0, 96.0, TEAL);

    if let Some(survey) = survey {
        let local = (survey.heading - bearing + 180.0).rem_euclid(360.0) - 180.0;
        let x = 162.0 + local.clamp(-46.0, 46.0) * 3.0;
        if local.abs() > 46.0 {
            let tail = x - 6.0 * local.signum();
            c.line(tail, 79.0, x, 84.0, AMBER);
            c.line(x, 84.0, tail, 89.0, AMBER);
        } else {
            c.diamond(x, 84.0, 4.0, AMBER);
        }
        c.line(12.0, 121.0, 312.0, 121.0, RULE);
        c.diamond(24.0, 136.0, 3.5, AMBER);
        let name_width = if survey.cue.is_some() { 147.0 } else { 205.0 };
        c.fit(survey.name, 36.0, 141.0, 16, name_width, PARCHMENT);
        let distance = format!("{} m", survey.distance);
        if let Some(cue) = survey.cue {
            c.right(cue.label(local, survey.distance), 258.0, 141.0, 13, TEAL);
        }
        c.right(&distance, 307.0, 141.0, 15, AMBER);
    }
}

pub fn hud(a: Hud<'_>, inventory: &Inventory, atlas: &Atlas) {
    prepare_text();
    let viewport = vec2(screen_width(), screen_height());
    let scale = (viewport.x / 1040.0)
        .min(viewport.y / 540.0)
        .clamp(0.01, 1.0);
    let c = Canvas {
        origin: Vec2::ZERO,
        scale,
    };
    let screen = viewport / scale;
    draw_navigation(c.sub(26.0, 24.0), a.realm, a.yaw, a.survey);

    let position = format!(
        "X {:+.0}   Y {:+.0}   Z {:+.0}",
        a.position.x, a.position.y, a.position.z
    );
    let status = match (a.flying, a.fps) {
        (true, Some(fps)) => Some(format!("FLIGHT   /   {fps} FPS")),
        (false, Some(fps)) => Some(format!("{fps} FPS")),
        (true, None) => Some("FLIGHT".to_owned()),
        (false, None) => None,
    };
    let readout_width = text_width(&position, 13).max(154.0) + 25.0;
    let readout = c.sub(screen.x - 26.0 - readout_width, 24.0);
    readout.plate(Rect::new(
        0.0,
        0.0,
        readout_width,
        if status.is_some() { 55.0 } else { 33.0 },
    ));
    readout.right(&position, readout_width - 12.0, 21.0, 13, PARCHMENT);
    if let Some(status) = status {
        readout.right(&status, readout_width - 12.0, 43.0, 13, TEAL);
    }

    let meters = readout.sub(
        0.0,
        if a.fps.is_some() || a.flying {
            65.0
        } else {
            42.0
        },
    );
    meters.plate(Rect::new(
        0.0,
        0.0,
        readout_width,
        if a.breath < 0.995 { 49.0 } else { 29.0 },
    ));
    draw_vital(
        meters,
        readout_width,
        15.0,
        "CONDITION",
        a.health,
        if a.health < 0.35 {
            color_u8!(247, 130, 103, 255)
        } else {
            AMBER
        },
    );
    if a.breath < 0.995 {
        draw_vital(meters, readout_width, 35.0, "BREATH", a.breath, TEAL);
    }

    let belt_width = 568.0;
    let belt_x = (screen.x - belt_width) * 0.5;
    let belt_y = screen.y - 135.0;
    draw_hud_belt(c.sub(belt_x, belt_y), inventory, atlas, a.equipment);

    let left = c.sub(26.0, screen.y - 93.0);
    left.plate(Rect::new(0.0, 0.0, 202.0, 70.0));
    let next = shortcut(left, 9.0, 10.0, "WASD", "Move");
    shortcut(left, next + 13.0, 10.0, "F", "Fly");
    let next = shortcut(left, 9.0, 39.0, "Shift", "Sprint");
    shortcut(left, next + 8.0, 39.0, "Space", "Jump");

    let right = c.sub(screen.x - 228.0, screen.y - 116.0);
    right.plate(Rect::new(0.0, 0.0, 202.0, 93.0));
    if a.focus {
        shortcut(right, 9.0, 10.0, "Esc", "Release cursor");
    } else {
        shortcut(right, 9.0, 10.0, "LMB", "Capture cursor");
    }
    let next = shortcut(right, 9.0, 37.0, "F2", "Photo");
    shortcut(right, next + 12.0, 37.0, "F3", "Metrics");
    let save_key = if cfg!(target_os = "macos") {
        "Cmd+S"
    } else {
        "Ctrl+S"
    };
    shortcut(right, 9.0, 64.0, save_key, "Save");

    if a.focus {
        draw_reticle(c.sub(screen.x * 0.5, screen.y * 0.5), a.target);
    }
    if let Some(notice) = a.notice.filter(|notice| !notice.is_empty()) {
        let width = (text_width(notice, 16) + 52.0).clamp(150.0, 568.0);
        let notice_c = c.sub((screen.x - width) * 0.5, belt_y - 49.0);
        notice_c.plate(Rect::new(0.0, 0.0, width, 34.0));
        notice_c.diamond(16.0, 17.0, 3.0, TEAL);
        notice_c.fit(notice, 31.0, 22.0, 16, width - 43.0, PARCHMENT);
    }
}

fn draw_vital(c: Canvas, width: f32, y: f32, label: &str, value: f32, color: Color) {
    c.text(label, 10.0, y + 3.0, 13, MUTED);
    let span = (width - 99.0) / 10.0;
    for segment in 0..10 {
        let x = width - 11.0 - (10 - segment) as f32 * span;
        let inside = Rect::new(x, y - 4.0, span - 2.0, 8.0);
        c.rect(inside, RULE);
        let filled = (value * 10.0 - segment as f32).clamp(0.0, 1.0);
        c.rect(Rect::new(x, inside.y, inside.w * filled, inside.h), color);
    }
}

fn draw_hud_belt(c: Canvas, inventory: &Inventory, atlas: &Atlas, equipment: &Equipment) {
    c.plate(Rect::new(0.0, 0.0, 568.0, 112.0));
    c.text("QUICK BELT", 14.0, 20.0, 13, AMBER);
    if let Some((kind, life)) = equipment.installed() {
        let drawn = equipment.equipped().is_some();
        let state = if drawn { "Drawn" } else { "Stowed" };
        let ink = if drawn { TEAL } else { MUTED };
        tool_shape(kind, c.point(118.0, 15.0), 25.0 * c.scale, 0.0);
        c.fit(
            &format!("{} / {state}", kind.name()),
            137.0,
            20.0,
            16,
            199.0,
            ink,
        );
        c.right(&format!("{life}/{}", kind.maximum()), 405.0, 20.0, 15, ink);
    }
    let selected = inventory
        .selected()
        .map_or("Empty slot", |stack| stack.block.name());
    c.right(selected, 552.0, 20.0, 15, PARCHMENT);
    for index in 0..BELT {
        let r = Rect::new(14.0 + index as f32 * 68.0, 28.0, 62.0, 51.0);
        draw_slot(
            c,
            atlas,
            r,
            inventory.slots[index],
            Some(index + 1),
            inventory.selected == index,
            false,
        );
    }
    shortcut(c, 14.0, 86.0, "E", "Field Kit");
    shortcut(c, 135.0, 86.0, "1-8", "Equip");
    if equipment.installed().is_some() {
        shortcut(c, 231.0, 86.0, "Q", "Draw / Stow");
    }
    shortcut(c, 353.0, 86.0, "Hold LMB", "Gather");
    shortcut(c, 484.0, 86.0, "RMB", "Build");
}

fn draw_reticle(c: Canvas, target: Option<Block>) {
    let ink = if target.is_some_and(Block::is_waypost) {
        TEAL
    } else {
        PARCHMENT
    };
    for (x, y) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        c.line(
            x * 5.0 + 1.0,
            y * 5.0 + 1.0,
            x * 10.0 + 1.0,
            y * 10.0 + 1.0,
            SHADOW,
        );
        c.line(x * 5.0, y * 5.0, x * 10.0, y * 10.0, ink);
    }
    c.diamond(0.0, 0.0, 1.5, ink);
    if let Some(block) = target {
        let action = if block.is_waypost() {
            Some("[R] Travel")
        } else if matches!(
            block,
            Block::Cache | Block::Trestle | Block::Runway | Block::Kiln
        ) {
            Some("[T] Inspect")
        } else {
            None
        };
        let name = block.name();
        let width = (text_width(name, 15) + 28.0).max(if action.is_some() { 112.0 } else { 62.0 });
        c.rect(
            Rect::new(
                -width * 0.5,
                23.0,
                width,
                if action.is_some() { 46.0 } else { 25.0 },
            ),
            CYPRESS,
        );
        c.line(-6.0, 23.0, 6.0, 23.0, ink);
        c.center(name, 0.0, 41.0, 15, PARCHMENT);
        if let Some(action) = action {
            c.center(action, 0.0, 60.0, 13, TEAL);
        }
    }
}

const KIT_W: f32 = 1000.0;
const KIT_H: f32 = 548.0;
const SLOTS_X: f32 = 26.0;
const SLOT_STEP: f32 = 66.0;
const RECIPE_X: f32 = 575.0;
const RECIPE_Y: f32 = 126.0;
const RECIPE_W: f32 = 376.0;
const RECIPE_STEP: f32 = 60.0;
const VISIBLE_RECIPES: usize = 5;
const RECIPE_COST: Rect = Rect::new(RECIPE_X, 430.0, 399.0, 53.0);
const PIN_FILTER: Rect = Rect::new(646.0, 84.0, 63.0, 27.0);
const RECIPE_SEARCH: Rect = Rect::new(718.0, 84.0, 114.0, 27.0);
const CLEAR_SEARCH: Rect = Rect::new(809.0, 84.0, 23.0, 27.0);

struct RecipeSearch {
    query: String,
    active: bool,
}

impl RecipeSearch {
    fn update(&mut self, pointer: Vec2, left: bool) {
        if (left && RECIPE_SEARCH.contains(pointer))
            || is_key_pressed(KeyCode::Slash) && !self.active
        {
            if !self.active {
                while get_char_pressed().is_some() {}
                self.active = true;
            }
        } else if left || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Escape) {
            self.active = false;
        }
        if !self.active {
            return;
        }
        let mut changed = false;
        if left && CLEAR_SEARCH.contains(pointer) && !self.query.is_empty() {
            self.query.clear();
            changed = true;
        } else if is_key_pressed(KeyCode::Backspace) && !self.query.is_empty() {
            self.query.pop();
            changed = true;
        }
        while let Some(typed) = get_char_pressed() {
            if self.query.len() < 30
                && (typed.is_ascii_alphanumeric() || matches!(typed, ' ' | '-'))
            {
                self.query.push(typed.to_ascii_lowercase());
                changed = true;
            }
        }
        if changed {
            RECIPE_SCROLL.set(0);
        }
    }

    fn matches(&self, recipe: &Recipe) -> bool {
        self.query.split_ascii_whitespace().all(|word| {
            let contains = |text: &str| {
                text.as_bytes()
                    .windows(word.len())
                    .any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
            };
            contains(recipe.name)
                || contains(recipe.output.block.name())
                || recipe
                    .inputs
                    .iter()
                    .any(|(block, _)| contains(block.name()))
        })
    }

    fn draw(&self, c: Canvas) {
        c.rect(RECIPE_SEARCH, WELL);
        c.outline(RECIPE_SEARCH, if self.active { TEAL } else { RULE });
        let label = if self.query.is_empty() {
            "/  Find"
        } else {
            &self.query
        };
        c.fit(
            label,
            RECIPE_SEARCH.x + 8.0,
            RECIPE_SEARCH.y + 18.0,
            14,
            RECIPE_SEARCH.w - 24.0,
            if self.query.is_empty() {
                MUTED
            } else {
                PARCHMENT
            },
        );
        if !self.query.is_empty() {
            c.center(
                "x",
                CLEAR_SEARCH.center().x,
                RECIPE_SEARCH.y + 18.0,
                15,
                AMBER,
            );
        } else if self.active {
            let x = RECIPE_SEARCH.right() - 8.0;
            c.line(
                x,
                RECIPE_SEARCH.y + 7.0,
                x,
                RECIPE_SEARCH.bottom() - 7.0,
                TEAL,
            );
        }
    }
}

#[derive(Clone, Copy)]
enum CraftNotice {
    Made(Block, u16),
    Unavailable(CraftAvailability),
}

enum RecipeOffer {
    Craft,
    Batch(u16),
    Unavailable(CraftAvailability),
}

impl RecipeOffer {
    fn for_recipe(inventory: &Inventory, recipe: &Recipe, batch: bool) -> Self {
        if batch && let Some(maximum) = inventory.maximum_batches(recipe) {
            return Self::Batch(maximum * recipe.output.count);
        }
        match inventory.craft_availability(recipe) {
            CraftAvailability::Ready => Self::Craft,
            unavailable => Self::Unavailable(unavailable),
        }
    }
}

impl CraftNotice {
    fn message(self) -> String {
        match self {
            Self::Made(block, quantity) => format!("Crafted {} x{quantity}", block.name()),
            Self::Unavailable(CraftAvailability::NoRoom) => "No room for crafted blocks".into(),
            Self::Unavailable(_) => "Missing ingredients".into(),
        }
    }
}

thread_local! {
    static RECIPE_SCROLL: Cell<usize> = const { Cell::new(0) };
    static PINNED_ONLY: Cell<bool> = const { Cell::new(false) };
    static SEARCH: RefCell<RecipeSearch> = const { RefCell::new(RecipeSearch { query: String::new(), active: false }) };
    static CRAFT_NOTICE: Cell<Option<(CraftNotice, f64)>> = const { Cell::new(None) };
}

pub fn blur_recipe_search() {
    SEARCH.with_borrow_mut(|search| search.active = false);
}

pub fn recipe_search_active() -> bool {
    SEARCH.with_borrow(|search| search.active)
}

pub(crate) fn set_field_kit_review_view(pinned_only: bool) {
    PINNED_ONLY.set(pinned_only);
    RECIPE_SCROLL.set(0);
    SEARCH.with_borrow_mut(|search| {
        search.query.clear();
        search.active = false;
    });
}

fn slot_rect(index: usize) -> Rect {
    let (col, top) = if index < BELT {
        (index, 115.0)
    } else {
        let pack = index - BELT;
        (pack % BELT, 222.0 + (pack / BELT) as f32 * SLOT_STEP)
    };
    Rect::new(SLOTS_X + col as f32 * SLOT_STEP, top, 59.0, 59.0)
}

fn recipe_rect(row: usize) -> Rect {
    Rect::new(
        RECIPE_X,
        RECIPE_Y + row as f32 * RECIPE_STEP,
        RECIPE_W,
        55.0,
    )
}

fn pin_rect(row: Rect) -> Rect {
    Rect::new(row.x + 242.0, row.y + 14.0, 29.0, 26.0)
}

fn craft_rect(row: Rect) -> Rect {
    Rect::new(row.right() - 97.0, row.y + 14.0, 86.0, 26.0)
}

fn scroll_button(down: bool) -> Rect {
    Rect::new(955.0, if down { 396.0 } else { RECIPE_Y }, 19.0, 25.0)
}

pub fn field_kit(inventory: &mut Inventory, atlas: &Atlas) -> Option<String> {
    prepare_text();
    let viewport = vec2(screen_width(), screen_height());
    let content = vec2(KIT_W, KIT_H);
    let scale = ((viewport.x - 24.0) / KIT_W)
        .min((viewport.y - 24.0) / KIT_H)
        .clamp(0.01, 1.0);
    let c = Canvas {
        origin: (viewport - content * scale) * 0.5,
        scale,
    };
    let pointer = (Vec2::from(mouse_position()) - c.origin) / scale;
    let logical_screen = Rect::new(
        -c.origin.x / scale,
        -c.origin.y / scale,
        viewport.x / scale,
        viewport.y / scale,
    );
    let left = is_mouse_button_pressed(MouseButton::Left);
    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);

    let hovered_slot = (0..SLOTS).find(|&index| slot_rect(index).contains(pointer));
    if left && PIN_FILTER.contains(pointer) {
        PINNED_ONLY.set(!PINNED_ONLY.get());
        RECIPE_SCROLL.set(0);
    }
    let pins_only = PINNED_ONLY.get();
    let matching: Vec<_> = SEARCH.with_borrow_mut(|search| {
        search.update(pointer, left);
        RECIPES
            .iter()
            .filter(|recipe| (!pins_only || inventory.pinned(recipe)) && search.matches(recipe))
            .collect()
    });
    let start_recipe = scroll_recipes(pointer, left, matching.len());
    let shown = &matching[start_recipe..(start_recipe + VISIBLE_RECIPES).min(matching.len())];
    let hovered_recipe = shown
        .iter()
        .enumerate()
        .find(|(row, _)| recipe_rect(*row).contains(pointer));

    let mut feedback = None;
    let hovered = hovered_slot.map(|index| (index, inventory.slots[index].is_some()));
    let belt = if recipe_search_active() {
        None
    } else {
        crate::pressed_belt_slot()
    };
    match stock_ui::action(hovered, inventory.cursor.is_some(), belt) {
        Action::Click { pocket, split } => inventory.click(pocket, split),
        Action::Transfer(pocket) => stock_ui::report_transfer(
            inventory.quick_move(pocket),
            if pocket < BELT {
                "No room in the pack"
            } else {
                "No room on the belt"
            },
        ),
        Action::Belt {
            pocket: Some(pocket),
            slot,
        } => inventory.swap_with_belt(pocket, slot),
        Action::Belt { pocket: None, slot } => inventory.selected = slot,
        Action::Gather(_) => inventory.collect_held(),
        Action::Spread(drag) => inventory.spread(drag.pockets(), drag.mode()),
        Action::None if left => {
            if let Some((row, recipe)) = hovered_recipe {
                if pin_rect(recipe_rect(row)).contains(pointer) {
                    inventory.toggle_pin(recipe);
                } else if craft_rect(recipe_rect(row)).contains(pointer) {
                    let count = if shift {
                        inventory.craft_maximum(recipe)
                    } else {
                        inventory.craft_quantity(recipe, 1)
                    };
                    let notice = count.map_or_else(
                        || CraftNotice::Unavailable(inventory.craft_availability(recipe)),
                        |count| CraftNotice::Made(recipe.output.block, count),
                    );
                    CRAFT_NOTICE.set(Some((notice, get_time() + 1.8)));
                    feedback = Some(notice.message());
                }
            }
        }
        Action::Pending | Action::None => {}
    }

    draw_rectangle(
        0.0,
        0.0,
        viewport.x,
        viewport.y,
        Color::new(0.025, 0.050, 0.044, 0.70),
    );
    draw_kit_frame(c, inventory, matching.len());
    c.rect(PIN_FILTER, if pins_only { SPRUCE } else { WELL });
    c.outline(
        PIN_FILTER,
        if pins_only || PIN_FILTER.contains(pointer) {
            TEAL
        } else {
            RULE
        },
    );
    c.center(
        "Pinned",
        PIN_FILTER.center().x,
        102.0,
        14,
        if pins_only { TEAL } else { MUTED },
    );
    SEARCH.with_borrow(|search| search.draw(c));
    if let Some((notice, warning)) = stock_ui::notice() {
        let ink = if warning { AMBER } else { TEAL };
        c.diamond(649.0, 39.0, 3.0, ink);
        c.text(&notice, 661.0, 44.0, 15, ink);
    } else if let Some((notice, expires)) = CRAFT_NOTICE.get().filter(|&(_, end)| get_time() < end)
    {
        let alpha = ((expires - get_time()) * 4.0).clamp(0.0, 1.0) as f32;
        c.diamond(649.0, 39.0, 3.0, Color { a: alpha, ..TEAL });
        c.text(
            &notice.message(),
            661.0,
            44.0,
            15,
            Color {
                a: alpha,
                ..PARCHMENT
            },
        );
    }
    for index in 0..SLOTS {
        let bounds = slot_rect(index);
        let stack = inventory.slots[index];
        let visited = stock_ui::visited(index);
        let blocked = visited
            && inventory
                .cursor
                .is_some_and(|held| !can_spread_into(held, stack));
        draw_slot(
            c,
            atlas,
            bounds,
            stack,
            (index < BELT).then_some(index + 1),
            index == inventory.selected,
            !blocked && (hovered_slot == Some(index) || visited),
        );
        if blocked {
            c.outline(bounds, AMBER);
        }
    }
    draw_kit_details(c, atlas, inventory, hovered_slot);
    for (row, recipe) in shown.iter().enumerate() {
        draw_recipe(
            c,
            atlas,
            recipe_rect(row),
            recipe,
            RecipeOffer::for_recipe(inventory, recipe, shift),
            inventory.pinned(recipe),
            pointer,
        );
    }
    if shown.is_empty() {
        let empty = if pins_only && SEARCH.with_borrow(|search| search.query.trim().is_empty()) {
            "No pinned recipes"
        } else {
            "No recipes match"
        };
        c.center(empty, 761.0, 213.0, 21, MUTED);
    }
    draw_scroll(c, pointer, start_recipe, matching.len());
    draw_recipe_cost(
        c,
        atlas,
        hovered_recipe.map(|(_, recipe)| *recipe),
        inventory,
        shift,
    );

    if let Some(stack) = inventory.cursor.filter(|_| hovered_recipe.is_none()) {
        let name = stack.block.name();
        let width = (text_width(name, 15) + 64.0).clamp(134.0, 270.0);
        let held = pointer_card(c, pointer, logical_screen, width, 56.0);
        held.plate(Rect::new(0.0, 0.0, width, 56.0));
        held.icon(atlas, stack.block, 23.0, 29.0, 29.0);
        held.text("IN HAND", 45.0, 20.0, 11, TEAL);
        held.fit(
            &format!("{name}  x{}", stack.count),
            45.0,
            40.0,
            15,
            width - 54.0,
            PARCHMENT,
        );
    } else if let Some(stack) = hovered_slot.and_then(|index| inventory.slots[index]) {
        draw_stack_tip(c, pointer, logical_screen, stack);
    } else if let Some((row, recipe)) = hovered_recipe
        && pin_rect(recipe_rect(row)).contains(pointer)
    {
        let tip = pointer_card(c, pointer, logical_screen, 119.0, 34.0);
        tip.plate(Rect::new(0.0, 0.0, 119.0, 34.0));
        tip.text(
            if inventory.pinned(recipe) {
                "Remove pin"
            } else {
                "Pin recipe"
            },
            10.0,
            22.0,
            15,
            AMBER,
        );
    }
    feedback
}

fn draw_kit_frame(c: Canvas, inventory: &Inventory, recipe_count: usize) {
    c.plate(Rect::new(0.0, 0.0, KIT_W, KIT_H));
    c.rect(Rect::new(1.0, 1.0, KIT_W - 2.0, 74.0), SPRUCE);
    c.outline(Rect::new(8.0, 8.0, KIT_W - 16.0, KIT_H - 16.0), RULE);
    c.rect(Rect::new(26.0, 22.0, 40.0, 35.0), WELL);
    c.outline(Rect::new(26.0, 22.0, 40.0, 35.0), BRASS);
    c.center("[+]", 46.0, 46.0, 18, TEAL);
    c.text("Field Kit", 80.0, 48.0, 34, PARCHMENT);
    shortcut(c, 898.0, 30.0, "E", "Close");
    c.line(9.0, 75.0, 991.0, 75.0, BRASS);
    c.line(559.0, 87.0, 559.0, 489.0, RULE);
    c.line(559.0, 87.0, 559.0, 103.0, AMBER);
    c.text("BELT", SLOTS_X, 104.0, 18, AMBER);
    c.right("HOVER + 1-8 TO SWAP", 547.0, 104.0, 14, MUTED);

    let used = inventory.slots[BELT..].iter().flatten().count();
    c.line(SLOTS_X, 187.0, 547.0, 187.0, RULE);
    c.text("PACK", SLOTS_X, 211.0, 18, AMBER);
    c.right(
        &format!("{used:02} / {} SLOTS", SLOTS - BELT),
        547.0,
        211.0,
        14,
        MUTED,
    );
    c.text("RECIPES", RECIPE_X, 104.0, 18, AMBER);
    c.right("HOLD SHIFT FOR BATCH", 973.0, 104.0, 13, MUTED);

    c.rect(Rect::new(9.0, 495.0, 982.0, 44.0), WELL);
    c.line(9.0, 495.0, 991.0, 495.0, BRASS);
    let next = shortcut(c, 27.0, 507.0, "LMB", "Pick up / Place / Drag evenly");
    let next = shortcut(c, next + 16.0, 507.0, "RMB", "Split / Drag one each");
    let next = shortcut(c, next + 16.0, 507.0, "Shift+Click", "Transfer");
    shortcut(c, next + 16.0, 507.0, "Double click", "Gather");
    if recipe_count > VISIBLE_RECIPES {
        shortcut(c, 850.0, 507.0, "Wheel", "Recipes");
    }
}

fn draw_slot(
    c: Canvas,
    atlas: &Atlas,
    r: Rect,
    stack: Option<Stack>,
    key_number: Option<usize>,
    selected: bool,
    hovered: bool,
) {
    let s = c.sub(r.x, r.y);
    let well = Rect::new(0.0, 0.0, r.w, r.h);
    s.rect(
        well,
        if selected {
            EQUIPPED
        } else if hovered {
            SPRUCE
        } else {
            WELL
        },
    );
    s.outline(
        well,
        if hovered {
            TEAL
        } else if selected {
            AMBER
        } else {
            RULE
        },
    );
    if selected {
        s.rect(Rect::new(1.0, 1.0, r.w - 2.0, 2.0), AMBER);
        s.diamond(r.w * 0.5, 1.0, 4.0, AMBER);
    }
    if let Some(stack) = stack {
        s.icon(atlas, stack.block, r.w * 0.5, r.h * 0.5 - 1.0, r.h * 0.64);
        let count = stack.count.to_string();
        let width = text_width(&count, 12) + 8.0;
        s.rect(
            Rect::new(r.w - width - 2.0, r.h - 17.0, width, 15.0),
            SHADOW,
        );
        s.right(&count, r.w - 6.0, r.h - 5.0, 12, PARCHMENT);
    } else {
        let (x, y) = (r.w * 0.5, r.h * 0.5);
        s.line(x - 3.0, y, x + 3.0, y, RULE);
        s.line(x, y - 3.0, x, y + 3.0, RULE);
    }
    if let Some(number) = key_number {
        s.text(
            &number.to_string(),
            6.0,
            15.0,
            12,
            if selected { AMBER } else { MUTED },
        );
    }
}

fn draw_kit_details(c: Canvas, atlas: &Atlas, inventory: &Inventory, hovered_slot: Option<usize>) {
    let panel = c.sub(SLOTS_X, 430.0);
    panel.rect(Rect::new(0.0, 0.0, 521.0, 53.0), SPRUCE);
    panel.outline(Rect::new(0.0, 0.0, 521.0, 53.0), RULE);
    let (label, stack) = if let Some(index) = hovered_slot {
        (
            if index < BELT {
                "BELT SLOT"
            } else {
                "PACK SLOT"
            },
            inventory.slots[index],
        )
    } else if let Some(held) = inventory.cursor {
        ("IN HAND", Some(held))
    } else {
        ("EQUIPPED", inventory.selected())
    };
    if let Some(stack) = stack {
        panel.icon(atlas, stack.block, 25.0, 27.0, 32.0);
    } else {
        panel.center("-", 25.0, 32.0, 19, MUTED);
    }
    panel.text(label, 52.0, 18.0, 11, TEAL);
    panel.fit(
        stack.map_or("Empty slot", |stack| stack.block.name()),
        52.0,
        40.0,
        19,
        363.0,
        PARCHMENT,
    );
    if let Some(stack) = stack {
        panel.right(&format!("QTY  {:02}", stack.count), 504.0, 33.0, 14, MUTED);
    }
}

fn draw_recipe(
    c: Canvas,
    atlas: &Atlas,
    bounds: Rect,
    recipe: &Recipe,
    offer: RecipeOffer,
    pinned: bool,
    pointer: Vec2,
) {
    let ready = !matches!(offer, RecipeOffer::Unavailable(_));
    let row = c.sub(bounds.x, bounds.y);
    let rect = Rect::new(0.0, 0.0, bounds.w, bounds.h);
    let hovered = bounds.contains(pointer);
    row.rect(rect, if hovered { SPRUCE } else { WELL });
    row.outline(rect, RULE);
    row.rect(
        Rect::new(1.0, 1.0, 3.0, bounds.h - 2.0),
        if ready { TEAL } else { BRASS },
    );
    row.icon(atlas, recipe.output.block, 27.0, 27.0, 33.0);
    row.line(49.0, 10.0, 49.0, 45.0, RULE);
    row.fit(recipe.name, 60.0, 22.0, 19, 173.0, PARCHMENT);
    let output_count = format!("x{}", recipe.output.count);
    row.right(&output_count, 43.0, 47.0, 11, MUTED);
    for (i, &(block, count)) in recipe.inputs.iter().take(5).enumerate() {
        let x = 69.0 + i as f32 * 43.0;
        row.icon(atlas, block, x, 39.0, 16.0);
        row.text(&count.to_string(), x + 11.0, 44.0, 15, PARCHMENT);
    }
    let action = match offer {
        RecipeOffer::Craft => std::borrow::Cow::Borrowed("CRAFT"),
        RecipeOffer::Batch(quantity) => format!("Batch x{quantity}").into(),
        RecipeOffer::Unavailable(CraftAvailability::NoRoom) => "No room".into(),
        RecipeOffer::Unavailable(_) => "Need items".into(),
    };
    let pin = pin_rect(rect);
    row.rect(pin, WELL);
    row.outline(
        pin,
        if pinned || pin_rect(bounds).contains(pointer) {
            AMBER
        } else {
            RULE
        },
    );
    row.center(
        if pinned { "*" } else { "Pin" },
        pin.center().x,
        32.0,
        14,
        if pinned { AMBER } else { MUTED },
    );
    let button = craft_rect(rect);
    let focused = ready && craft_rect(bounds).contains(pointer);
    let (fill, ink) = match (ready, focused) {
        (_, true) => (TEAL, WELL),
        (true, false) => (SPRUCE, TEAL),
        (false, false) => (CYPRESS, MUTED),
    };
    row.rect(button, fill);
    row.outline(button, if ready { TEAL } else { RULE });
    row.center(&action, button.x + button.w * 0.5, 32.0, 14, ink);
}

fn scroll_recipes(pointer: Vec2, left: bool, total: usize) -> usize {
    let limit = total.saturating_sub(VISIBLE_RECIPES);
    let scroll_area = Rect::new(
        RECIPE_X,
        RECIPE_Y,
        399.0,
        RECIPE_STEP * VISIBLE_RECIPES as f32,
    );
    let (_, wheel) = mouse_wheel();
    RECIPE_SCROLL.with(|scroll| {
        let current = scroll.get();
        let up = (left && scroll_button(false).contains(pointer))
            || (wheel > 0.0 && scroll_area.contains(pointer));
        let down = (left && scroll_button(true).contains(pointer))
            || (wheel < 0.0 && scroll_area.contains(pointer));
        let next = (current.saturating_sub(usize::from(up)) + usize::from(down)).min(limit);
        scroll.set(next);
        next
    })
}

fn draw_scroll(c: Canvas, pointer: Vec2, offset: usize, total: usize) {
    let limit = total.saturating_sub(VISIBLE_RECIPES);
    if limit == 0 {
        return;
    }
    for (down, active) in [(false, offset > 0), (true, offset < limit)] {
        let r = scroll_button(down);
        let ink = if active { AMBER } else { MUTED };
        c.rect(
            r,
            if active && r.contains(pointer) {
                SPRUCE
            } else {
                WELL
            },
        );
        c.outline(r, if active { BRASS } else { RULE });
        let x = r.x + r.w * 0.5;
        let y = r.y + r.h * 0.5;
        let sign = if down { -1.0 } else { 1.0 };
        c.line(x - 4.0, y + sign * 2.0, x, y - sign * 2.0, ink);
        c.line(x, y - sign * 2.0, x + 4.0, y + sign * 2.0, ink);
    }
    let track = Rect::new(962.0, 158.0, 5.0, 231.0);
    c.rect(track, RULE);
    let grip = (track.h * VISIBLE_RECIPES as f32 / total as f32).max(15.0);
    let top = track.y + (track.h - grip) * offset as f32 / limit as f32;
    c.rect(Rect::new(track.x, top, track.w, grip), AMBER);
}

fn pointer_card(c: Canvas, pointer: Vec2, viewport: Rect, width: f32, height: f32) -> Canvas {
    let left = viewport.x + 7.0;
    let top = viewport.y + 7.0;
    let right = (viewport.right() - width - 7.0).max(left);
    let bottom = (viewport.bottom() - height - 8.0).max(top);
    let x = if pointer.x + 18.0 <= right {
        pointer.x + 18.0
    } else {
        pointer.x - width - 14.0
    };
    let y = if pointer.y + 18.0 <= bottom {
        pointer.y + 18.0
    } else {
        pointer.y - height - 14.0
    };
    c.sub(x.clamp(left, right), y.clamp(top, bottom))
}

fn draw_stack_tip(c: Canvas, pointer: Vec2, viewport: Rect, stack: Stack) {
    let name = stack.block.name();
    let width = (text_width(name, 17) + 30.0).clamp(124.0, 310.0);
    let tip = pointer_card(c, pointer, viewport, width, 52.0);
    tip.plate(Rect::new(0.0, 0.0, width, 52.0));
    tip.fit(name, 12.0, 22.0, 17, width - 24.0, PARCHMENT);
    tip.text(&format!("Quantity  {}", stack.count), 12.0, 42.0, 13, MUTED);
}

fn draw_recipe_cost(
    c: Canvas,
    atlas: &Atlas,
    recipe: Option<&Recipe>,
    inventory: &Inventory,
    shift: bool,
) {
    c.rect(RECIPE_COST, SPRUCE);
    c.outline(RECIPE_COST, RULE);
    let cost = c.sub(RECIPE_COST.x, RECIPE_COST.y);
    let Some(recipe) = recipe else {
        cost.text("Hover a recipe to see its cost", 13.0, 32.0, 17, MUTED);
        return;
    };
    let batch = shift.then(|| inventory.maximum_batches(recipe)).flatten();
    let width = RECIPE_COST.w;
    let heading = if batch.is_some() {
        "TOTAL INGREDIENTS"
    } else {
        "INGREDIENTS"
    };
    cost.text(heading, 13.0, 17.0, 13, AMBER);
    cost.right("HAVE / NEED", width - 13.0, 17.0, 13, MUTED);
    let cell = (width - 20.0) / recipe.inputs.len().max(1) as f32;
    for (i, &(block, count)) in recipe.inputs.iter().enumerate() {
        let x = 12.0 + cell * i as f32;
        let owned = inventory.owned(block);
        let count = count * batch.unwrap_or(1);
        let quantity = format!("{owned} / {count}");
        let label = (cell - 34.0 - text_width(&quantity, 16)).max(8.0);
        cost.icon(atlas, block, x + 8.0, 36.0, 16.0);
        cost.fit(block.name(), x + 21.0, 42.0, 15, label, PARCHMENT);
        cost.right(
            &quantity,
            x + cell - 8.0,
            42.0,
            16,
            if owned < count { AMBER } else { TEAL },
        );
    }
}
