use std::borrow::Cow;

use macroquad::prelude::*;

use crate::art::Atlas;
use crate::inventory::{BELT, Inventory, SLOTS, Stack, can_spread_into, valid_stack};
use crate::stock_ui::{self, Action};
use crate::workshop::{FIRINGS, Facing, Firing, Machine, MachineKind, RunwaySupply, Slot};
use crate::world::Block;

const CYPRESS: Color = Color::new(0.054, 0.091, 0.079, 0.99);
const SPRUCE: Color = Color::new(0.091, 0.146, 0.126, 1.0);
const WELL: Color = Color::new(0.038, 0.067, 0.057, 1.0);
const SHADOW: Color = Color::new(0.018, 0.031, 0.026, 0.88);
const PARCHMENT: Color = Color::new(0.96, 0.91, 0.79, 1.0);
const MUTED: Color = Color::new(0.68, 0.74, 0.65, 1.0);
const AMBER: Color = Color::new(0.94, 0.69, 0.37, 1.0);
const BRASS: Color = Color::new(0.47, 0.40, 0.26, 1.0);
const TEAL: Color = Color::new(0.46, 0.84, 0.77, 1.0);
const RULE: Color = Color::new(0.25, 0.36, 0.31, 1.0);
const SELECTED: Color = Color::new(0.23, 0.193, 0.126, 1.0);
const SIGNAL: Color = Color::new(0.12, 0.25, 0.21, 1.0);

const WIDTH: f32 = 886.0;
const HEIGHT: f32 = 522.0;
const PAYLOAD: Rect = Rect::new(18.0, 82.0, 424.0, 170.0);
const SETTINGS: Rect = Rect::new(18.0, 264.0, 424.0, 165.0);
const STOCK: Rect = Rect::new(458.0, 82.0, 410.0, 347.0);
const INSPECT: Rect = Rect::new(18.0, 441.0, 850.0, 34.0);
const FILTER_BUTTONS: [(Rect, &str); 3] = [
    (Rect::new(174.0, 367.0, 89.0, 31.0), "Use belt"),
    (Rect::new(270.0, 367.0, 89.0, 31.0), "Use held"),
    (Rect::new(366.0, 367.0, 61.0, 31.0), "Clear"),
];
const KILN_FUELS: [Block; 3] = [Block::Log, Block::Boards, Block::Ember];

#[derive(Clone, Copy)]
struct Canvas {
    origin: Vec2,
    scale: f32,
}

impl Canvas {
    fn panel(viewport: Vec2) -> Self {
        let scale = ((viewport.x - 24.0) / WIDTH)
            .min((viewport.y - 24.0) / HEIGHT)
            .clamp(0.01, 1.12);
        Self {
            origin: (viewport - vec2(WIDTH, HEIGHT) * scale) * 0.5,
            scale,
        }
    }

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
        draw_rectangle_lines(p.x, p.y, end.x - p.x, end.y - p.y, 2.0, ink);
    }

    fn line(self, a: Vec2, b: Vec2, ink: Color) {
        let a = self.point(a.x, a.y);
        let b = self.point(b.x, b.y);
        draw_line(a.x, a.y, b.x, b.y, self.scale.max(1.0), ink);
    }

    fn rule(self, left: f32, right: f32, y: f32, ink: Color) {
        self.line(vec2(left, y), vec2(right, y), ink);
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

    fn center(self, value: &str, x: f32, y: f32, size: u16, ink: Color) {
        self.text(value, x - text_width(value, size) * 0.5, y, size, ink);
    }

    fn fit(self, value: &str, x: f32, y: f32, size: u16, width: f32, ink: Color) {
        let p = self.point(x, y);
        let (font_size, font_scale) = type_size(size);
        draw_text_ex(
            value,
            p.x,
            p.y,
            TextParams {
                font_size,
                font_scale: font_scale * self.scale * (width / text_width(value, size)).min(1.0),
                color: ink,
                ..Default::default()
            },
        );
    }

    fn icon(self, atlas: &Atlas, block: Block, x: f32, y: f32, size: f32) {
        atlas.icon(block, self.point(x, y), size * self.scale);
    }

    fn plate(self, r: Rect, fill: Color, rim: Color) {
        self.rect(r, fill);
        self.outline(r, rim);
    }

    fn shortcut(self, x: f32, y: f32, key: &str, action: &str) -> f32 {
        let width = text_width(key, 15) + 15.0;
        self.plate(Rect::new(x, y, width, 23.0), WELL, BRASS);
        self.center(key, x + width * 0.5, y + 16.0, 15, AMBER);
        let action_x = x + width + 8.0;
        self.text(action, action_x, y + 16.0, 16, PARCHMENT);
        action_x + text_width(action, 16)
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
        // Use the HUD's font sizes so no glyph allocations are needed while drawing the panel.
        const GLYPHS: &str =
            " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+-/%\\[].,;:!?'°";
        for size in [18, 36] {
            measure_text(GLYPHS, None, size, 1.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pocket {
    Stock(usize),
    Cargo,
    Payload(Slot),
}

impl Pocket {
    fn index(self) -> usize {
        match self {
            Self::Stock(index) => index,
            Self::Cargo => Slot::Output.pocket(),
            Self::Payload(slot) => slot.pocket(),
        }
    }

    fn rect(self) -> Rect {
        match self {
            Self::Stock(index) => {
                let x = 471.0 + (index % BELT) as f32 * 48.5;
                let y = if index < BELT {
                    146.0
                } else {
                    231.0 + ((index - BELT) / BELT) as f32 * 54.0
                };
                Rect::new(x, y, 45.0, 47.0)
            }
            Self::Cargo => Rect::new(179.0, 144.0, 77.0, 58.0),
            Self::Payload(slot) => {
                let x = match slot {
                    Slot::Feed => 34.0,
                    Slot::Fuel => 148.0,
                    Slot::Output => 345.0,
                };
                Rect::new(x, 144.0, 77.0, 58.0)
            }
        }
    }

    fn stack(self, machine: &Machine, kit: &Inventory) -> Option<Stack> {
        match self {
            Self::Stock(index) => kit.slots[index],
            Self::Cargo => machine.stack(Slot::Output),
            Self::Payload(slot) => machine.stack(slot),
        }
    }

    fn rejection(self, machine: &Machine, block: Block, belt_swap: bool) -> Option<&'static str> {
        let slot = match self {
            Self::Stock(_) => return None,
            Self::Cargo => Slot::Output,
            Self::Payload(slot) => slot,
        };
        machine
            .deposit_rejection(slot, block)
            .map(|reason| match self {
                Self::Payload(Slot::Output) if belt_swap => {
                    "Use an empty belt pocket to take output"
                }
                _ => reason,
            })
    }

    fn drag_rejection(self, machine: &Machine, kit: &Inventory) -> Option<&'static str> {
        let held = kit.cursor.filter(|_| stock_ui::visited(self.index()))?;
        self.rejection(machine, held.block, false).or_else(|| {
            (!can_spread_into(held, self.stack(machine, kit)))
                .then_some("Spread needs an empty pocket or a matching stack with room")
        })
    }

    fn click(self, machine: &mut Machine, kit: &mut Inventory, split: bool) {
        match self {
            Self::Stock(index) => kit.click(index, split),
            Self::Cargo => machine.click(Slot::Output, kit, split),
            Self::Payload(slot) => machine.click(slot, kit, split),
        }
    }

    fn transfer(self, machine: &mut Machine, kit: &mut Inventory) {
        match self {
            Self::Stock(index) => stock_ui::report_transfer(
                machine.store_from_kit(index, kit),
                "Pocket is full or contains other stock",
            ),
            Self::Cargo => stock_ui::report_transfer(
                machine.take_to_kit(Slot::Output, kit),
                "No room in the field kit",
            ),
            Self::Payload(slot) => stock_ui::report_transfer(
                machine.take_to_kit(slot, kit),
                "No room in the field kit",
            ),
        }
    }
}

fn direction_button(index: usize) -> Rect {
    Rect::new(107.0 + index as f32 * 81.0, 278.0, 76.0, 34.0)
}

fn direction_labels(facing: Facing) -> (&'static str, &'static str) {
    match facing {
        Facing::North => ("N", "+Z"),
        Facing::East => ("E", "-X"),
        Facing::South => ("S", "-Z"),
        Facing::West => ("W", "+X"),
    }
}

fn opposite(facing: Facing) -> Facing {
    match facing {
        Facing::North => Facing::South,
        Facing::East => Facing::West,
        Facing::South => Facing::North,
        Facing::West => Facing::East,
    }
}

// Each action has an availability flag. Its value may itself be empty when clearing.
fn filter_choices(machine: &Machine, kit: &Inventory) -> [Option<Option<Block>>; 3] {
    let source = |stack: Option<Stack>| {
        stack
            .filter(|&stack| valid_stack(stack))
            .map(|stack| Some(stack.block))
    };
    [
        source(kit.selected()),
        source(kit.cursor),
        machine.filter.map(|_| None),
    ]
}

fn pockets(kind: MachineKind) -> impl Iterator<Item = Pocket> {
    let payload: &[_] = match kind {
        MachineKind::Kiln => &[
            Pocket::Payload(Slot::Feed),
            Pocket::Payload(Slot::Fuel),
            Pocket::Payload(Slot::Output),
        ],
        MachineKind::Runway => &[Pocket::Cargo],
    };
    (0..SLOTS).map(Pocket::Stock).chain(payload.iter().copied())
}

fn click_settings(machine: &mut Machine, kit: &Inventory, pointer: Vec2) {
    for (index, facing) in Facing::ALL.into_iter().enumerate() {
        if direction_button(index).contains(pointer) {
            machine.facing = facing;
        }
    }
    if machine.kind == MachineKind::Runway {
        for ((rect, _), value) in FILTER_BUTTONS.into_iter().zip(filter_choices(machine, kit)) {
            if let Some(filter) = value.filter(|_| rect.contains(pointer)) {
                machine.filter = filter;
            }
        }
    }
}

pub fn draw(machine: &mut Machine, kit: &mut Inventory, atlas: &Atlas, supply: RunwaySupply) {
    prepare_text();
    let viewport = vec2(screen_width(), screen_height());
    let c = Canvas::panel(viewport);
    let pointer = (Vec2::from(mouse_position()) - c.origin) / c.scale;
    let left = is_mouse_button_pressed(MouseButton::Left);
    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
    let hovered = pockets(machine.kind).find(|pocket| pocket.rect().contains(pointer));
    let active = hovered.map(|pocket| (pocket.index(), pocket.stack(machine, kit).is_some()));
    let action = stock_ui::action(active, kit.cursor.is_some(), crate::pressed_belt_slot());
    draw_rectangle(
        0.0,
        0.0,
        viewport.x,
        viewport.y,
        Color::new(0.023, 0.045, 0.039, 0.72),
    );
    let kiln = machine.kind == MachineKind::Kiln;
    draw_frame(c, atlas, machine.kind.block());
    draw_payload(c, machine, kiln, supply);
    draw_stock(c, kit);
    draw_settings(c, pointer, machine, kit, atlas, kiln);
    for pocket in pockets(machine.kind) {
        let over = hovered == Some(pocket) || stock_ui::visited(pocket.index());
        let blocked = pocket.drag_rejection(machine, kit).is_some();
        draw_pocket(c, atlas, machine, kit, pocket, over && !blocked);
        if blocked {
            c.outline(pocket.rect(), AMBER);
        }
    }
    draw_readout(c, atlas, hovered, machine, kit, shift);
    if let Some(stack) = kit.cursor {
        draw_held(c, atlas, viewport, pointer, hovered, stack);
    }
    // Paint the machine and its supply from the same state before applying a click.
    match action {
        Action::Click { pocket, split } => {
            if let Some(target) = hovered.filter(|target| target.index() == pocket) {
                if let Some(reason) = kit
                    .cursor
                    .and_then(|held| target.rejection(machine, held.block, false))
                {
                    stock_ui::reject(reason);
                } else {
                    target.click(machine, kit, split);
                }
            }
        }
        Action::Transfer(pocket) => {
            if let Some(target) = hovered.filter(|target| target.index() == pocket) {
                target.transfer(machine, kit);
            }
        }
        Action::Belt {
            pocket: Some(pocket),
            slot,
        } if pocket < SLOTS => kit.swap_with_belt(pocket, slot),
        Action::Belt {
            pocket: Some(pocket),
            slot,
        } => {
            if let Some(payload) = Slot::from_pocket(pocket)
                && !machine.swap_with_belt(kit, payload, slot)
                && let Some(reason) = hovered
                    .zip(kit.slots[slot])
                    .and_then(|(target, stack)| target.rejection(machine, stack.block, true))
            {
                stock_ui::reject(reason);
            }
        }
        Action::Belt { pocket: None, slot } => kit.selected = slot,
        Action::Gather(pocket) => machine.collect_held(kit, pocket >= SLOTS),
        Action::Spread(drag) => machine.spread(kit, drag.pockets(), drag.mode()),
        Action::None if left => click_settings(machine, kit, pointer),
        Action::None | Action::Pending => {}
    }
}

fn draw_frame(c: Canvas, atlas: &Atlas, block: Block) {
    c.rect(Rect::new(4.0, 6.0, WIDTH, HEIGHT), SHADOW);
    c.plate(Rect::new(0.0, 0.0, WIDTH, HEIGHT), CYPRESS, BRASS);
    c.rect(Rect::new(1.0, 1.0, WIDTH - 2.0, 68.0), SPRUCE);
    c.rule(1.0, WIDTH - 1.0, 69.0, BRASS);
    c.rule(0.0, 28.0, 0.0, AMBER);
    c.line(Vec2::ZERO, vec2(0.0, 13.0), AMBER);
    c.rule(WIDTH - 28.0, WIDTH, HEIGHT, AMBER);
    c.line(vec2(WIDTH, HEIGHT - 13.0), vec2(WIDTH, HEIGHT), AMBER);

    c.plate(Rect::new(18.0, 12.0, 49.0, 45.0), WELL, BRASS);
    c.icon(atlas, block, 42.5, 34.5, 34.0);
    c.text("WORKSHOP", 81.0, 27.0, 15, AMBER);
    c.text(block.name(), 80.0, 55.0, 35, PARCHMENT);
    let close_width = text_width("T / E / Esc", 15) + text_width("Close", 16) + 23.0;
    c.shortcut(868.0 - close_width, 23.0, "T / E / Esc", "Close");

    let x = c.shortcut(18.0, 487.0, "LMB", "Pick up / Place");
    let x = c.shortcut(x + 25.0, 487.0, "RMB", "Split / Place one");
    let x = c.shortcut(x + 25.0, 487.0, "Shift+Click", "Transfer");
    c.shortcut(x + 25.0, 487.0, "1-8", "Swap / Select");
}

fn draw_stock(c: Canvas, kit: &Inventory) {
    c.plate(STOCK, SPRUCE, RULE);
    c.text("Field kit", 471.0, 112.0, 26, PARCHMENT);
    c.right("Double-click to gather", 855.0, 111.0, 14, MUTED);
    for (name, slots, baseline) in [
        ("BELT", &kit.slots[..BELT], 136.0),
        ("PACK", &kit.slots[BELT..], 221.0),
    ] {
        c.text(name, 471.0, baseline, 16, AMBER);
        c.right(
            &format!(
                "{} / {} filled",
                slots.iter().flatten().count(),
                slots.len()
            ),
            855.0,
            baseline,
            15,
            MUTED,
        );
    }
    c.rule(471.0, 855.0, 204.0, RULE);
    c.text(
        "Pick up first / L-drag evenly / R-drag one each",
        471.0,
        412.0,
        15,
        MUTED,
    );
}

fn draw_pocket(
    c: Canvas,
    atlas: &Atlas,
    machine: &Machine,
    kit: &Inventory,
    pocket: Pocket,
    hovered: bool,
) {
    let r = pocket.rect();
    let selected = matches!(pocket, Pocket::Stock(index) if index == kit.selected);
    let fill = if selected {
        SELECTED
    } else if hovered {
        SIGNAL
    } else {
        WELL
    };
    let machine_slot = !matches!(pocket, Pocket::Stock(_));
    let rim = if hovered {
        TEAL
    } else if selected || machine_slot {
        BRASS
    } else {
        RULE
    };
    c.plate(r, fill, rim);
    if selected {
        c.rect(Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, 2.0), AMBER);
    }
    let center = r.center();
    if let Some(stack) = pocket.stack(machine, kit) {
        let size = if machine_slot { 38.0 } else { 30.0 };
        c.icon(atlas, stack.block, center.x, center.y - 1.0, size);
        let count = stack.count.to_string();
        let width = text_width(&count, 16) + 8.0;
        c.rect(
            Rect::new(r.right() - width - 2.0, r.bottom() - 18.0, width, 16.0),
            SHADOW,
        );
        c.right(&count, r.right() - 6.0, r.bottom() - 5.0, 16, PARCHMENT);
    } else {
        c.rule(center.x - 4.0, center.x + 4.0, center.y, rim);
        c.line(center - vec2(0.0, 4.0), center + vec2(0.0, 4.0), rim);
    }
    if let Pocket::Stock(index) = pocket
        && index < BELT
    {
        let ink = if selected {
            AMBER
        } else if hovered {
            TEAL
        } else {
            MUTED
        };
        c.text(&(index + 1).to_string(), r.x + 4.0, r.y + 14.0, 14, ink);
    }
}

fn firing(machine: &Machine) -> Option<&'static Firing> {
    let feed = machine.stack(Slot::Feed)?;
    FIRINGS.iter().find(|recipe| recipe.input == feed.block)
}

fn draw_payload(c: Canvas, machine: &Machine, kiln: bool, supply: RunwaySupply) {
    c.plate(PAYLOAD, SPRUCE, BRASS);
    c.text("Payload", 34.0, 112.0, 26, PARCHMENT);
    let (state, detail, guidance, ink) = if kiln {
        let (state, detail, ink) = kiln_state(machine);
        (state, Cow::Borrowed(detail), None, ink)
    } else {
        runway_state(machine, supply)
    };
    let cap_width = text_width(state, 16) + 24.0;
    let cap = Rect::new(426.0 - cap_width, 93.0, cap_width, 25.0);
    c.plate(cap, WELL, if ink == MUTED { RULE } else { ink });
    c.center(state, cap.center().x, 111.0, 16, ink);
    c.rule(34.0, 426.0, 122.0, RULE);

    if kiln {
        c.text("FEED", 34.0, 139.0, 14, MUTED);
        c.text("FUEL", 148.0, 139.0, 14, MUTED);
        c.text("OUTPUT", 345.0, 139.0, 14, AMBER);
        c.center("+", 129.5, 180.0, 21, BRASS);
        arrow(c, 238.0, 332.0, 173.0, ink);
    } else {
        c.center("CARGO", Pocket::Cargo.rect().center().x, 139.0, 14, AMBER);
        let intake = Rect::new(34.0, 144.0, 118.0, 58.0);
        c.text("INTAKE", intake.x, 139.0, 14, MUTED);
        c.plate(intake, WELL, RULE);
        c.center("Rear or sides", intake.center().x, 169.0, 18, PARCHMENT);
        let rear = opposite(machine.facing).name();
        c.center(
            &format!("Cache at {rear}"),
            intake.center().x,
            189.0,
            14,
            MUTED,
        );

        let send = Rect::new(304.0, 144.0, 118.0, 58.0);
        c.text("FRONT SEND", send.x, 139.0, 14, MUTED);
        c.plate(send, WELL, RULE);
        c.center(machine.facing.name(), send.center().x, 180.0, 22, PARCHMENT);
        arrow(c, 158.0, 173.0, 173.0, RULE);
        arrow(c, 263.0, 297.0, 173.0, ink);
    }

    if kiln {
        c.text(&detail, 34.0, 223.0, 17, PARCHMENT);
        let progress = machine.progress().clamp(0.0, 1.0);
        c.right(&format!("{:.0}%", progress * 100.0), 426.0, 223.0, 16, ink);
        let track = Rect::new(34.0, 231.0, 392.0, 7.0);
        c.rect(track, WELL);
        c.rect(
            Rect::new(track.x, track.y, track.w * progress, track.h),
            ink,
        );
        let ticks = firing(machine).map_or(8, |recipe| recipe.ticks);
        for step in 1..ticks {
            let x = track.x + track.w * f32::from(step) / f32::from(ticks);
            c.line(vec2(x, track.y), vec2(x, track.bottom()), SPRUCE);
        }
    } else {
        c.fit(&detail, 34.0, 223.0, 17, 392.0, PARCHMENT);
        if let Some(guidance) = guidance {
            c.text(guidance, 34.0, 242.0, 16, MUTED);
        }
    }
}

fn arrow(c: Canvas, left: f32, right: f32, y: f32, ink: Color) {
    c.rule(left, right, y, ink);
    c.line(vec2(right - 7.0, y - 5.0), vec2(right, y), ink);
    c.line(vec2(right - 7.0, y + 5.0), vec2(right, y), ink);
}

fn runway_state(
    machine: &Machine,
    supply: RunwaySupply,
) -> (&'static str, Cow<'static, str>, Option<&'static str>, Color) {
    let (state, detail, ink) = match (machine.stack(Slot::Output), supply) {
        (None, RunwaySupply::Rejected { stack, filter }) => {
            return (
                "Filter blocked",
                format!(
                    "{} x{} rejected by {}",
                    stack.block.name(),
                    stack.count,
                    filter.name()
                )
                .into(),
                Some("Clear the filter or set it to match."),
                AMBER,
            );
        }
        _ if machine.throughput() => (
            "Transferring",
            "Cargo moved during the latest workshop tick",
            TEAL,
        ),
        (Some(stack), _)
            if !valid_stack(Stack {
                count: stack.count.saturating_add(1),
                ..stack
            }) =>
        {
            (
                "Cargo full",
                "Needs a compatible receiver with space",
                AMBER,
            )
        }
        (Some(_), _) => (
            "Cargo queued",
            "Transfers when a receiver ahead can take it",
            TEAL,
        ),
        (None, RunwaySupply::Available) => (
            "Intake ready",
            "Compatible cargo is queued at the intake",
            TEAL,
        ),
        (None, RunwaySupply::Waiting) => (
            "Awaiting supply",
            "Connected source has no cargo ready",
            MUTED,
        ),
        (None, RunwaySupply::Disconnected) => {
            ("Ready", "Load cargo by hand or connect a source", MUTED)
        }
    };
    (state, detail.into(), None, ink)
}

fn kiln_state(machine: &Machine) -> (&'static str, &'static str, Color) {
    if machine.active() {
        return if machine.progress() > 0.0 {
            ("Firing", "Batch in progress", TEAL)
        } else {
            ("Ready to fire", "Waiting for the next workshop tick", TEAL)
        };
    }
    let Some(recipe) = firing(machine) else {
        return if machine.stack(Slot::Feed).is_some() {
            (
                "Invalid feed",
                "Choose a material from the firing recipes",
                AMBER,
            )
        } else if machine.stack(Slot::Output).is_some() {
            (
                "Output ready",
                "Collect output or send it to a receiver",
                TEAL,
            )
        } else {
            (
                "Awaiting feed",
                "Load a firing material in the feed slot",
                MUTED,
            )
        };
    };
    if machine.stack(Slot::Output).is_some_and(|stack| {
        stack.block != recipe.output.block
            || !valid_stack(Stack {
                block: stack.block,
                count: stack.count.saturating_add(recipe.output.count),
            })
    }) {
        (
            "Output blocked",
            "Clear space for the next fired batch",
            AMBER,
        )
    } else if machine.stack(Slot::Fuel).is_none() {
        ("Needs fuel", "Add fuel to start the next batch", AMBER)
    } else {
        ("Ready", "Waiting for the next workshop tick", MUTED)
    }
}

fn draw_settings(
    c: Canvas,
    pointer: Vec2,
    machine: &Machine,
    kit: &Inventory,
    atlas: &Atlas,
    kiln: bool,
) {
    c.plate(SETTINGS, SPRUCE, RULE);
    c.text("Facing", 34.0, 302.0, 20, PARCHMENT);
    for (index, facing) in Facing::ALL.into_iter().enumerate() {
        let (label, axis) = direction_labels(facing);
        let r = direction_button(index);
        let selected = machine.facing == facing;
        button(c, r, r.contains(pointer), true, selected);
        c.text(
            label,
            r.x + 11.0,
            301.0,
            20,
            if selected { TEAL } else { PARCHMENT },
        );
        c.right(axis, r.right() - 10.0, 301.0, 16, MUTED);
    }
    c.rule(34.0, 426.0, 325.0, RULE);
    if kiln {
        draw_recipes(c, machine, atlas);
    } else {
        draw_filter(c, pointer, machine, kit, atlas);
    }
}

fn button(c: Canvas, r: Rect, hovered: bool, enabled: bool, selected: bool) {
    let (fill, edge) = if selected || (enabled && hovered) {
        (SIGNAL, TEAL)
    } else if enabled {
        (WELL, BRASS)
    } else {
        (WELL, RULE)
    };
    c.plate(r, fill, edge);
    if selected {
        c.rect(Rect::new(r.x + 2.0, r.bottom() - 3.0, r.w - 4.0, 2.0), TEAL);
    }
}

fn draw_filter(c: Canvas, pointer: Vec2, machine: &Machine, kit: &Inventory, atlas: &Atlas) {
    c.text("CARGO FILTER", 34.0, 350.0, 16, AMBER);
    c.text("Applies to incoming cargo", 174.0, 350.0, 16, MUTED);
    c.plate(Rect::new(34.0, 363.0, 130.0, 39.0), WELL, RULE);
    if let Some(block) = machine.filter {
        c.icon(atlas, block, 53.0, 382.5, 24.0);
        c.fit(block.name(), 71.0, 388.0, 16, 86.0, TEAL);
    } else {
        c.text("Any block", 45.0, 388.0, 18, PARCHMENT);
    }
    for ((r, label), choice) in FILTER_BUTTONS.into_iter().zip(filter_choices(machine, kit)) {
        button(c, r, r.contains(pointer), choice.is_some(), false);
        c.center(
            label,
            r.center().x,
            388.0,
            17,
            if choice.is_some() { PARCHMENT } else { MUTED },
        );
    }
}

fn draw_recipes(c: Canvas, machine: &Machine, atlas: &Atlas) {
    c.text("FIRING RECIPES", 34.0, 349.0, 16, AMBER);
    c.right("TICKS", 312.0, 349.0, 14, MUTED);
    c.text("FUEL", 340.0, 349.0, 16, AMBER);
    c.line(vec2(327.0, 337.0), vec2(327.0, 416.0), RULE);
    let current = firing(machine);
    let step = (68.0 / FIRINGS.len().max(1) as f32).min(21.0);
    for (row, recipe) in FIRINGS.iter().enumerate() {
        let y = 353.0 + step * row as f32;
        let chosen = current.is_some_and(|current| current.input == recipe.input);
        if chosen {
            c.rect(Rect::new(34.0, y, 285.0, step - 1.0), SIGNAL);
        }
        let ink = if chosen { TEAL } else { PARCHMENT };
        c.icon(atlas, recipe.input, 44.0, y + step * 0.5, 15.0);
        c.text(
            &format!("{} x1", recipe.input.name()),
            56.0,
            y + step * 0.5 + 5.0,
            16,
            ink,
        );
        arrow(c, 123.0, 140.0, y + step * 0.5, BRASS);
        c.icon(atlas, recipe.output.block, 153.0, y + step * 0.5, 15.0);
        c.fit(
            &format!("{} x{}", recipe.output.block.name(), recipe.output.count),
            165.0,
            y + step * 0.5 + 5.0,
            16,
            118.0,
            ink,
        );
        c.right(
            &recipe.ticks.to_string(),
            313.0,
            y + step * 0.5 + 5.0,
            15,
            MUTED,
        );
    }
    for (index, block) in KILN_FUELS.into_iter().enumerate() {
        let y = 363.0 + 18.0 * index as f32;
        c.icon(atlas, block, 348.0, y, 15.0);
        c.text(block.name(), 362.0, y + 5.0, 16, PARCHMENT);
    }
    c.text("1 per batch", 340.0, 420.0, 15, MUTED);
}

fn draw_readout(
    c: Canvas,
    atlas: &Atlas,
    hovered: Option<Pocket>,
    machine: &Machine,
    kit: &Inventory,
    shift: bool,
) {
    let (label, empty, help) = match hovered {
        Some(Pocket::Stock(i)) if i < BELT => (
            format!("BELT {}", i + 1),
            "Empty",
            if shift { "Transfer to machine" } else { "" },
        ),
        Some(Pocket::Stock(i)) => (
            format!("PACK {}", i - BELT + 1),
            "Empty",
            if shift { "Transfer to machine" } else { "" },
        ),
        Some(Pocket::Cargo) => {
            let hint = if shift {
                "Take to field kit"
            } else {
                "Machine intake at rear or sides. Cache intake at rear."
            };
            ("CARGO".to_owned(), "Empty", hint)
        }
        Some(Pocket::Payload(slot)) => {
            let (label, hint) = match slot {
                Slot::Feed => ("FEED", "Firing materials only"),
                Slot::Fuel => ("FUEL", "One fuel block per batch"),
                Slot::Output => ("OUTPUT", "Take only"),
            };
            (
                label.to_owned(),
                "Empty",
                if shift { "Take to field kit" } else { hint },
            )
        }
        None => ("SELECTED".to_owned(), "Empty belt slot", ""),
    };
    let drag_warning = hovered.and_then(|pocket| pocket.drag_rejection(machine, kit));
    let deposit_warning = hovered
        .zip(kit.cursor)
        .filter(|_| !shift)
        .and_then(|(pocket, held)| pocket.rejection(machine, held.block, false));
    let stack = hovered.map_or_else(|| kit.selected(), |pocket| pocket.stack(machine, kit));
    c.plate(INSPECT, WELL, RULE);
    c.text(
        &label,
        32.0,
        463.0,
        15,
        if hovered.is_some() { TEAL } else { AMBER },
    );
    c.line(vec2(124.0, 449.0), vec2(124.0, 467.0), RULE);
    if let Some(stack) = stack {
        c.icon(atlas, stack.block, 144.0, 458.0, 20.0);
        c.text(stack.block.name(), 161.0, 464.0, 19, PARCHMENT);
        c.right(&format!("QTY {}", stack.count), 853.0, 463.0, 16, PARCHMENT);
    } else {
        c.text(empty, 137.0, 464.0, 19, MUTED);
    }
    if let Some(reason) = drag_warning {
        c.right(reason, 765.0, 463.0, 16, AMBER);
    } else if let Some((notice, warning)) = stock_ui::notice() {
        c.right(
            &notice,
            765.0,
            463.0,
            16,
            if warning { AMBER } else { TEAL },
        );
    } else if let Some(reason) = deposit_warning {
        c.right(reason, 765.0, 463.0, 16, AMBER);
    } else {
        c.right(help, 765.0, 463.0, 16, MUTED);
    }
}

fn draw_held(
    c: Canvas,
    atlas: &Atlas,
    viewport: Vec2,
    pointer: Vec2,
    hovered: Option<Pocket>,
    stack: Stack,
) {
    let value = format!("{}  x{}", stack.block.name(), stack.count);
    let width = (text_width(&value, 18) + 54.0).max(137.0);
    let size = vec2(width, 53.0);
    let mouse = c.point(pointer.x, pointer.y);
    let inset = Vec2::splat(7.0);
    let limit = (viewport - size * c.scale - inset).max(inset);
    let gap = 16.0 * c.scale;
    let (left, right) = hovered.map_or((mouse.x, mouse.x), |pocket| {
        let r = pocket.rect();
        (c.point(r.x, 0.0).x, c.point(r.right(), 0.0).x)
    });
    let mut origin = vec2(right + gap, mouse.y + gap);
    if origin.x > limit.x {
        origin.x = left - size.x * c.scale - gap;
    }
    if origin.y > limit.y
        || (mouse.y < c.point(0.0, INSPECT.y).y
            && origin.y + size.y * c.scale > c.point(0.0, INSPECT.y).y)
    {
        origin.y = mouse.y - size.y * c.scale - gap;
    }
    let card = Canvas {
        origin: origin.clamp(inset, limit),
        ..c
    };
    card.rect(Rect::new(3.0, 4.0, size.x, size.y), SHADOW);
    card.plate(Rect::new(0.0, 0.0, size.x, size.y), WELL, AMBER);
    card.icon(atlas, stack.block, 23.0, 27.0, 29.0);
    card.text("IN HAND", 45.0, 20.0, 14, AMBER);
    card.text(&value, 45.0, 40.0, 18, PARCHMENT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{storage::Cache, workshop, world::Realm};
    use std::collections::{BTreeMap, HashMap};

    #[test]
    fn runway_status_shows_current_rejection_when_cargo_is_empty() {
        let pos = [0, 0, 0];
        let mut machine = Machine::new(MachineKind::Runway, Facing::North);
        machine.filter = Some(Block::Glaze);
        let rejected = RunwaySupply::Rejected {
            stack: Stack {
                block: Block::Brick,
                count: 2,
            },
            filter: Block::Glaze,
        };
        let mut kit = Inventory::starter();
        kit.cursor = Some(Stack {
            block: Block::Glaze,
            count: 1,
        });
        machine.click(Slot::Output, &mut kit, false);
        assert_eq!(runway_state(&machine, rejected).0, "Cargo queued");

        let mut cells = BTreeMap::from([(pos, machine)]);
        let realm = Realm::Lowlands;
        let mut caches = HashMap::from([((realm, [0, 0, 1]), Cache::default())]);
        assert!(workshop::pulse(realm, &mut cells, &mut caches));
        let machine = &cells[&pos];
        assert_eq!(
            runway_state(machine, RunwaySupply::Disconnected).0,
            "Transferring"
        );
        let (title, detail, guidance, _) = runway_state(machine, rejected);
        assert_eq!(title, "Filter blocked");
        assert_eq!(detail, "Brick x2 rejected by Blue Glaze");
        assert_eq!(guidance, Some("Clear the filter or set it to match."));
    }
}
