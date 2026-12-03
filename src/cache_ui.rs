use macroquad::prelude::*;

use crate::art::Atlas;
use crate::inventory::{BELT, Inventory, SLOTS, Stack, can_spread_into};
use crate::stock_ui::{self, Action};
use crate::storage::{CACHE_SLOTS, Cache};

const CYPRESS: Color = Color::new(0.054, 0.091, 0.079, 0.98);
const SPRUCE: Color = Color::new(0.091, 0.146, 0.126, 1.0);
const WELL: Color = Color::new(0.042, 0.074, 0.063, 1.0);
const SHADOW: Color = Color::new(0.018, 0.031, 0.026, 0.86);
const PARCHMENT: Color = Color::new(0.96, 0.91, 0.79, 1.0);
const MUTED: Color = Color::new(0.68, 0.74, 0.65, 1.0);
const AMBER: Color = Color::new(0.94, 0.69, 0.37, 1.0);
const BRASS: Color = Color::new(0.43, 0.37, 0.24, 1.0);
const TEAL: Color = Color::new(0.46, 0.84, 0.77, 1.0);
const RULE: Color = Color::new(0.24, 0.34, 0.29, 1.0);
const EQUIPPED: Color = Color::new(0.21, 0.18, 0.12, 1.0);

const WIDTH: f32 = 916.0;
const HEIGHT: f32 = 510.0;
const KIT_X: f32 = 24.0;
const KIT_RIGHT: f32 = 546.0;
const CACHE_X: f32 = 586.0;
const CACHE_RIGHT: f32 = 890.0;
const READOUT_Y: f32 = 435.0;
const CACHE_COLUMNS: usize = 4;
const CACHE_ROWS: [char; 4] = ['A', 'B', 'C', 'D'];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pocket {
    Kit(usize),
    Cache(usize),
}

impl Pocket {
    fn index(self) -> usize {
        match self {
            Self::Kit(index) => index,
            Self::Cache(index) => SLOTS + index,
        }
    }

    fn at(index: usize) -> Option<Self> {
        if index < SLOTS {
            Some(Self::Kit(index))
        } else {
            (index < SLOTS + CACHE_SLOTS).then_some(Self::Cache(index - SLOTS))
        }
    }

    fn rect(self) -> Rect {
        match self {
            Self::Kit(index) if index < BELT => {
                Rect::new(KIT_X + index as f32 * 66.0, 137.0, 60.0, 56.0)
            }
            Self::Kit(index) => {
                let pack = index - BELT;
                Rect::new(
                    KIT_X + (pack % BELT) as f32 * 66.0,
                    230.0 + (pack / BELT) as f32 * 65.0,
                    60.0,
                    56.0,
                )
            }
            Self::Cache(index) => Rect::new(
                CACHE_X + (index % CACHE_COLUMNS) as f32 * 78.0,
                137.0 + (index / CACHE_COLUMNS) as f32 * 74.0,
                70.0,
                57.0,
            ),
        }
    }

    fn stack(self, kit: &Inventory, cache: &Cache) -> Option<Stack> {
        match self {
            Self::Kit(index) => kit.slots[index],
            Self::Cache(index) => cache.slots[index],
        }
    }

    fn click(self, kit: &mut Inventory, cache: &mut Cache, split: bool) {
        match self {
            Self::Kit(index) => kit.click(index, split),
            Self::Cache(index) => cache.click(kit, index, split),
        }
    }
}

fn cache_address(index: usize) -> String {
    let row = CACHE_ROWS[index / CACHE_COLUMNS];
    let column = index % CACHE_COLUMNS + 1;
    format!("{row}{column}")
}

#[derive(Clone, Copy)]
struct Canvas {
    origin: Vec2,
    scale: f32,
}

impl Canvas {
    fn point(self, x: f32, y: f32) -> Vec2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn rect(self, r: Rect, ink: Color) {
        let p = self.point(r.x, r.y);
        draw_rectangle(p.x, p.y, r.w * self.scale, r.h * self.scale, ink);
    }

    fn outline(self, r: Rect, ink: Color) {
        let p = self.point(r.x, r.y).round();
        let end = self.point(r.right(), r.bottom()).round();
        // Macroquad draws half the requested thickness inside the rectangle.
        draw_rectangle_lines(p.x, p.y, end.x - p.x, end.y - p.y, 2.0, ink);
    }

    fn line(self, x1: f32, y1: f32, x2: f32, y2: f32, ink: Color) {
        let a = self.point(x1, y1);
        let b = self.point(x2, y2);
        draw_line(a.x, a.y, b.x, b.y, 1.0, ink);
    }

    fn text(self, value: &str, x: f32, y: f32, size: u16, ink: Color) {
        let p = self.point(x, y);
        let (font_size, font_scale) = type_size(size);
        draw_text_ex(
            value,
            p.x,
            p.y,
            TextParams {
                font_size,
                font_scale: font_scale * self.scale,
                color: ink,
                ..Default::default()
            },
        );
    }

    fn right(self, value: &str, x: f32, y: f32, size: u16, ink: Color) {
        self.text(value, x - text_width(value, size), y, size, ink);
    }

    fn control(self, x: f32, y: f32, key: &str, action: &str) {
        let width = text_width(key, 15) + 14.0;
        let cap = Rect::new(x, y, width, 23.0);
        self.rect(cap, WELL);
        self.outline(cap, BRASS);
        self.text(key, x + 7.0, y + 16.0, 15, AMBER);
        self.text(action, x + width + 9.0, y + 16.0, 16, PARCHMENT);
    }
}

fn type_size(size: u16) -> (u16, f32) {
    let raster = if size < 24 { 18 } else { 36 };
    (raster, f32::from(size) / f32::from(raster))
}

fn text_width(value: &str, size: u16) -> f32 {
    let (raster, scale) = type_size(size);
    measure_text(value, None, raster, scale).width
}

fn prepare_text() {
    thread_local! {
        static PREPARED_DPI: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    }
    let dpi = screen_dpi_scale();
    if PREPARED_DPI.replace(dpi) != dpi {
        // Preload the same glyphs as the HUD before the font atlas is used by this panel.
        const GLYPHS: &str =
            " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+-/\\[].,;:!?'°";
        for size in [18, 36] {
            measure_text(GLYPHS, None, size, 1.0);
        }
    }
}

pub fn draw(kit: &mut Inventory, cache: &mut Cache, atlas: &Atlas) {
    prepare_text();
    let viewport = vec2(screen_width(), screen_height());
    let scale = ((viewport.x - 24.0) / WIDTH)
        .min((viewport.y - 24.0) / HEIGHT)
        .clamp(0.01, 1.0);
    let c = Canvas {
        origin: (viewport - vec2(WIDTH, HEIGHT) * scale) * 0.5,
        scale,
    };
    let mouse = Vec2::from(mouse_position());
    let pointer = (mouse - c.origin) / c.scale;
    let pockets = (0..SLOTS)
        .map(Pocket::Kit)
        .chain((0..cache.slots.len()).map(Pocket::Cache));
    let hovered = pockets
        .clone()
        .find(|pocket| pocket.rect().contains(pointer));
    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
    let active = hovered.map(|pocket| (pocket.index(), pocket.stack(kit, cache).is_some()));
    match stock_ui::action(active, kit.cursor.is_some(), crate::pressed_belt_slot()) {
        Action::Click { pocket, split } => {
            if let Some(pocket) = Pocket::at(pocket) {
                pocket.click(kit, cache, split);
            }
        }
        Action::Transfer(pocket) => match Pocket::at(pocket) {
            Some(Pocket::Kit(index)) => {
                stock_ui::report_transfer(cache.store_from_kit(kit, index), "No room in the cache")
            }
            Some(Pocket::Cache(index)) => {
                stock_ui::report_transfer(cache.take_to_kit(kit, index), "No room in the field kit")
            }
            None => {}
        },
        Action::Belt { pocket, slot } => match pocket.and_then(Pocket::at) {
            Some(Pocket::Kit(index)) => kit.swap_with_belt(index, slot),
            Some(Pocket::Cache(index)) => cache.swap_with_belt(kit, index, slot),
            None => kit.selected = slot,
        },
        Action::Gather(pocket) => cache.collect_held(kit, pocket >= SLOTS),
        Action::Spread(drag) => cache.spread(kit, drag.pockets(), drag.mode()),
        Action::None | Action::Pending => {}
    }

    draw_rectangle(
        0.0,
        0.0,
        viewport.x,
        viewport.y,
        Color::new(0.025, 0.050, 0.044, 0.70),
    );
    draw_frame(c, kit, cache);
    for pocket in pockets {
        let stack = pocket.stack(kit, cache);
        let visited = stock_ui::visited(pocket.index());
        let blocked = visited && kit.cursor.is_some_and(|held| !can_spread_into(held, stack));
        draw_pocket(
            c,
            atlas,
            pocket,
            stack,
            pocket == Pocket::Kit(kit.selected),
            !blocked && (hovered == Some(pocket) || visited),
        );
        if blocked {
            c.outline(pocket.rect(), AMBER);
        }
    }
    draw_readout(c, kit, cache, hovered, shift);
    if let Some(stack) = kit.cursor {
        draw_held(c, atlas, viewport, mouse, hovered, stack);
    }
}

fn draw_frame(c: Canvas, kit: &Inventory, cache: &Cache) {
    let frame = Rect::new(0.0, 0.0, WIDTH, HEIGHT);
    c.rect(Rect::new(3.0, 5.0, WIDTH, HEIGHT), SHADOW);
    c.rect(frame, CYPRESS);
    c.rect(Rect::new(1.0, 1.0, WIDTH - 2.0, 69.0), SPRUCE);
    c.outline(frame, BRASS);
    c.line(0.0, 0.0, 27.0, 0.0, AMBER);
    c.line(0.0, 0.0, 0.0, 13.0, AMBER);
    c.line(WIDTH - 27.0, HEIGHT, WIDTH, HEIGHT, AMBER);
    c.line(WIDTH, HEIGHT - 13.0, WIDTH, HEIGHT, AMBER);
    c.line(1.0, 70.0, WIDTH - 1.0, 70.0, BRASS);

    let seal = Rect::new(24.0, 19.0, 43.0, 34.0);
    c.rect(seal, WELL);
    c.outline(seal, BRASS);
    c.text("[--]", 45.5 - text_width("[--]", 19) * 0.5, 42.0, 19, AMBER);
    c.text("Supply Cache", 82.0, 47.0, 34, PARCHMENT);
    c.control(764.0, 24.0, "Esc / E", "Close");

    c.text("Field Kit", KIT_X, 102.0, 23, PARCHMENT);
    c.right(
        "Pick up first / L-drag evenly / R-drag one each",
        KIT_RIGHT,
        101.0,
        15,
        MUTED,
    );
    c.line(KIT_X, 110.0, KIT_RIGHT, 110.0, RULE);
    c.text("BELT", KIT_X, 129.0, 16, AMBER);
    c.right(
        &pocket_count(&kit.slots[..BELT]),
        KIT_RIGHT,
        129.0,
        15,
        MUTED,
    );
    c.line(KIT_X, 203.0, KIT_RIGHT, 203.0, RULE);
    c.text("PACK", KIT_X, 222.0, 16, AMBER);
    c.right(
        &pocket_count(&kit.slots[BELT..]),
        KIT_RIGHT,
        222.0,
        15,
        MUTED,
    );

    let tray = Rect::new(570.0, 83.0, 336.0, 343.0);
    c.rect(tray, SPRUCE);
    c.outline(tray, BRASS);
    c.text("Cache pockets", CACHE_X, 115.0, 23, PARCHMENT);
    c.right(&pocket_count(&cache.slots), CACHE_RIGHT, 115.0, 15, MUTED);
    c.line(CACHE_X, 124.0, CACHE_RIGHT, 124.0, BRASS);
    c.right("Double-click to gather", KIT_RIGHT, 429.0, 14, MUTED);

    c.control(KIT_X, 477.0, "LMB", "Pick up / Place");
    c.control(242.0, 477.0, "RMB", "Split / Place one");
    c.control(470.0, 477.0, "Shift+Click", "Transfer");
    c.control(694.0, 477.0, "1-8", "Swap / Select");
}

fn pocket_count(slots: &[Option<Stack>]) -> String {
    let used = slots.iter().flatten().count();
    format!("{used:02} / {:02} filled", slots.len())
}

fn draw_pocket(
    c: Canvas,
    atlas: &Atlas,
    pocket: Pocket,
    stack: Option<Stack>,
    equipped: bool,
    hovered: bool,
) {
    let r = pocket.rect();
    let surface = if equipped {
        EQUIPPED
    } else if hovered {
        SPRUCE
    } else {
        WELL
    };
    c.rect(r, surface);
    c.outline(r, if hovered { TEAL } else { RULE });
    if equipped {
        c.rect(Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, 2.0), AMBER);
    }
    let center = r.center();
    if let Some(stack) = stack {
        atlas.icon(stack.block, c.point(center.x, center.y), 33.0 * c.scale);
        let count = stack.count.to_string();
        let width = text_width(&count, 15) + 8.0;
        c.rect(
            Rect::new(r.right() - width - 2.0, r.bottom() - 18.0, width, 16.0),
            SHADOW,
        );
        c.right(&count, r.right() - 6.0, r.bottom() - 5.0, 15, PARCHMENT);
    } else {
        c.line(center.x - 3.0, center.y, center.x + 3.0, center.y, RULE);
        c.line(center.x, center.y - 3.0, center.x, center.y + 3.0, RULE);
    }
    let label = match pocket {
        Pocket::Kit(index) if index < BELT => (index + 1).to_string(),
        Pocket::Kit(_) => return,
        Pocket::Cache(index) => cache_address(index),
    };
    let ink = if hovered {
        TEAL
    } else if equipped {
        AMBER
    } else {
        MUTED
    };
    c.text(&label, r.x + 5.0, r.y + 15.0, 14, ink);
}

fn draw_readout(c: Canvas, kit: &Inventory, cache: &Cache, hovered: Option<Pocket>, shift: bool) {
    let strip = Rect::new(KIT_X, READOUT_Y, CACHE_RIGHT - KIT_X, 32.0);
    c.rect(strip, WELL);
    c.outline(strip, RULE);
    let (label, stack) = match hovered {
        Some(Pocket::Kit(index)) if index < BELT => {
            (format!("BELT {}", index + 1), kit.slots[index])
        }
        Some(Pocket::Kit(index)) => (format!("PACK {:02}", index - BELT + 1), kit.slots[index]),
        Some(Pocket::Cache(index)) => (
            format!("CACHE {}", cache_address(index)),
            cache.slots[index],
        ),
        None => ("EQUIPPED".to_owned(), kit.selected()),
    };
    c.text(
        &label,
        36.0,
        456.0,
        14,
        if hovered.is_some() { TEAL } else { AMBER },
    );
    c.line(144.0, 442.0, 144.0, 460.0, RULE);
    c.text(
        stack.map_or("Empty pocket", |stack| stack.block.name()),
        158.0,
        457.0,
        19,
        PARCHMENT,
    );
    if let Some(stack) = stack {
        c.right(&format!("QTY {}", stack.count), 877.0, 456.0, 15, MUTED);
    }
    if let Some((notice, warning)) = stock_ui::notice() {
        c.right(
            &notice,
            775.0,
            456.0,
            16,
            if warning { AMBER } else { TEAL },
        );
    } else if let Some(pocket) = hovered.filter(|_| shift && stack.is_some()) {
        let destination = match pocket {
            Pocket::Kit(_) => "Send to cache",
            Pocket::Cache(_) => "Send to field kit",
        };
        c.right(destination, 775.0, 456.0, 15, AMBER);
    }
}

fn draw_held(
    c: Canvas,
    atlas: &Atlas,
    viewport: Vec2,
    mouse: Vec2,
    hovered: Option<Pocket>,
    stack: Stack,
) {
    let item = format!("{}  x{}", stack.block.name(), stack.count);
    let size = vec2((text_width(&item, 18) + 61.0).max(145.0), 55.0);
    let extent = size * c.scale;
    let inset = 6.0;
    let gap = 16.0 * c.scale;
    let limit = (viewport - extent - vec2(3.0, 4.0)).max(Vec2::splat(inset));
    // Keep both the target pocket and the inspection strip readable while placing a stack.
    let (left, right, below_limit) = if let Some(pocket) = hovered {
        let r = pocket.rect();
        (
            c.point(r.x, 0.0).x,
            c.point(r.right(), 0.0).x,
            limit.y.min(c.point(0.0, READOUT_Y).y - extent.y - 5.0),
        )
    } else {
        (mouse.x, mouse.x, limit.y)
    };
    let x = if right + gap <= limit.x {
        right + gap
    } else {
        left - extent.x - gap
    };
    let y = if mouse.y + gap <= below_limit {
        mouse.y + gap
    } else {
        mouse.y - extent.y - gap
    };
    let badge = Canvas {
        origin: vec2(x, y).clamp(Vec2::splat(inset), limit),
        ..c
    };
    badge.rect(Rect::new(3.0, 4.0, size.x, size.y), SHADOW);
    let body = Rect::new(0.0, 0.0, size.x, size.y);
    badge.rect(body, WELL);
    badge.outline(body, AMBER);
    atlas.icon(stack.block, badge.point(25.0, 27.0), 30.0 * badge.scale);
    badge.text("IN HAND", 49.0, 20.0, 13, AMBER);
    badge.text(&item, 49.0, 41.0, 18, PARCHMENT);
}
