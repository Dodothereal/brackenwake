use super::{
    AMBER, Atlas, BRASS, Canvas, EQUIPPED, Equipment, Inventory, MUTED, PARCHMENT, RULE, SPRUCE,
    TEAL, ToolKind, WELL, key, prepare_text, shortcut,
};
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrestleAction {
    Fit(ToolKind),
    Draw(ToolKind),
}

struct ToolButton {
    caption: &'static str,
    action: Option<TrestleAction>,
}

fn tool_buttons(
    kind: ToolKind,
    life: Option<u16>,
    in_hand: bool,
    can_pay: bool,
) -> [Option<ToolButton>; 2] {
    let fit = can_pay.then_some(TrestleAction::Fit(kind));
    let primary = match life {
        None => Some(ToolButton {
            caption: if can_pay {
                "Fit tool"
            } else {
                "Fit - need materials"
            },
            action: fit,
        }),
        Some(_) if !in_hand => Some(ToolButton {
            caption: "Draw free",
            action: Some(TrestleAction::Draw(kind)),
        }),
        Some(_) => None,
    };
    let refit = life
        .is_some_and(|life| life < kind.maximum())
        .then_some(ToolButton {
            caption: if can_pay {
                "Refit tool"
            } else {
                "Refit - need materials"
            },
            action: fit,
        });
    [primary, refit]
}

pub fn forge(equipment: &Equipment, inventory: &Inventory, atlas: &Atlas) -> Option<TrestleAction> {
    prepare_text();
    let viewport = vec2(screen_width(), screen_height());
    let extent = vec2(752.0, 512.0);
    let scale = ((viewport.x - 26.0) / extent.x)
        .min((viewport.y - 26.0) / extent.y)
        .clamp(0.05, 1.0);
    let c = Canvas {
        origin: (viewport - extent * scale) * 0.5,
        scale,
    };
    draw_rectangle(0.0, 0.0, viewport.x, viewport.y, color_u8!(4, 12, 9, 183));
    c.plate(Rect::new(0.0, 0.0, extent.x, extent.y));
    c.text("Outpost Trestle", 23.0, 47.0, 29, PARCHMENT);
    shortcut(c, 640.0, 27.0, "T / E", "Close");
    c.line(22.0, 64.0, 730.0, 64.0, RULE);

    let hand = equipment.equipped().map(|(kind, _)| kind);
    let belt = equipment.installed().map(|(kind, _)| kind);
    let hand_label = hand.map_or_else(
        || "Bare hands".to_owned(),
        |kind| format!("In hand / {}", kind.name()),
    );
    c.text(&hand_label, 23.0, 88.0, 17, MUTED);
    let rack_count = ToolKind::ALL
        .into_iter()
        .filter(|&kind| Some(kind) != belt && equipment.durability(kind).is_some())
        .count();
    c.right(&format!("In rack / {rack_count}"), 730.0, 88.0, 17, MUTED);

    let mouse = (Vec2::from(mouse_position()) - c.origin) / c.scale;
    let click = is_mouse_button_pressed(MouseButton::Left);
    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
    let controls = [
        ("1", KeyCode::Key1),
        ("2", KeyCode::Key2),
        ("3", KeyCode::Key3),
        ("4", KeyCode::Key4),
    ];
    let mut choice = None;
    for (i, (kind, (number, code))) in ToolKind::ALL.into_iter().zip(controls).enumerate() {
        let x = 22.0 + (i % 2) as f32 * 360.0;
        let y = 105.0 + (i / 2) as f32 * 187.0;
        let section = c.sub(x, y);
        let in_hand = hand == Some(kind);
        let life = equipment.durability(kind);
        let edge = if in_hand { TEAL } else { BRASS };
        let card = Rect::new(0.0, 0.0, 348.0, 175.0);
        section.rect(card, SPRUCE);
        section.outline(card, edge);
        section.rect(Rect::new(13.0, 13.0, 66.0, 68.0), WELL);
        section.outline(Rect::new(13.0, 13.0, 66.0, 68.0), RULE);
        tool_shape(kind, section.point(46.0, 47.0), 66.0 * c.scale, 0.0);
        section.text(kind.name(), 92.0, 34.0, 22, PARCHMENT);
        section.text(
            match kind {
                ToolKind::FieldAdze => "Timber and brush",
                ToolKind::RiftPick => "Stone and crystal",
                ToolKind::SiltSpade => "Dirt, sand and clay",
                ToolKind::KilnChisel => "Fired brick and blue glaze",
            },
            92.0,
            56.0,
            17,
            TEAL,
        );
        let condition = life.map_or_else(
            || format!("Unfitted / {} uses", kind.maximum()),
            |life| {
                let position = if in_hand {
                    "In hand"
                } else if belt == Some(kind) {
                    "Stowed"
                } else {
                    "In rack"
                };
                format!("{position} / {life} of {} uses", kind.maximum())
            },
        );
        section.text(
            &condition,
            92.0,
            78.0,
            17,
            if in_hand { PARCHMENT } else { MUTED },
        );
        section.line(13.0, 93.0, 335.0, 93.0, RULE);
        section.text("Cost", 13.0, 116.0, 15, MUTED);
        for (index, &(block, count)) in kind.cost().iter().enumerate() {
            let item_x = 64.0 + index as f32 * 94.0;
            let owned = inventory.owned(block);
            let (amount, ink) = if owned >= count {
                (format!("{count}"), PARCHMENT)
            } else {
                (format!("{owned}/{count}"), AMBER)
            };
            section.icon(atlas, block, item_x, 111.0, 19.0);
            section.fit(
                &format!("{amount} {}", block.name()),
                item_x + 13.0,
                116.0,
                15,
                65.0,
                ink,
            );
        }
        let buttons = tool_buttons(kind, life, in_hand, inventory.can_pay(kind.cost()));
        if buttons.iter().all(Option::is_none) {
            section.center("Fitted at full condition", 174.0, 152.0, 16, MUTED);
        }
        let split = buttons.iter().all(Option::is_some);
        let pressed = is_key_pressed(code);
        let shift_number = format!("Shift+{number}");
        for (index, button) in buttons.into_iter().enumerate() {
            let Some(ToolButton { caption, action }) = button else {
                continue;
            };
            let is_refit = index == 1;
            let button = if split {
                Rect::new(13.0 + index as f32 * 166.0, 128.0, 156.0, 36.0)
            } else {
                Rect::new(13.0, 128.0, 322.0, 36.0)
            };
            let enabled = action.is_some();
            let over = button.contains(mouse - vec2(x, y));
            let highlighted = enabled && over;
            section.rect(button, if highlighted { EQUIPPED } else { WELL });
            let ink = if highlighted {
                AMBER
            } else if enabled {
                TEAL
            } else {
                MUTED
            };
            section.outline(button, if enabled { ink } else { RULE });
            if let Some(action) = action {
                let binding = if is_refit {
                    shift_number.as_str()
                } else {
                    number
                };
                let key_width = key(section, button.x + 8.0, button.y + 8.0, binding);
                let text_left = button.x + key_width + 16.0;
                let text_center = (text_left + button.right()) * 0.5;
                section.center(caption, text_center, button.y + 23.0, 17, ink);
                if click && over || pressed && shift == is_refit {
                    choice.get_or_insert(action);
                }
            } else {
                section.center(caption, button.center().x, button.y + 23.0, 15, ink);
            }
        }
    }
    shortcut(c, 22.0, 481.0, "1-4", "Draw or fit");
    shortcut(c, 255.0, 481.0, "Shift+1-4", "Refit a worn tool");
    shortcut(c, 527.0, 481.0, "Q", "Stow or draw in the field");
    choice
}

pub fn tool_shape(kind: ToolKind, center: Vec2, size: f32, radians: f32) {
    let pose = Mat2::from_angle(radians);
    let p = |x, y| center + pose * vec2(x, y) * size;
    let oak = color_u8!(172, 111, 63, 255);
    let grip = color_u8!(77, 67, 45, 255);
    let silver = color_u8!(139, 165, 165, 255);
    let dark = color_u8!(44, 64, 71, 255);
    let binding = color_u8!(224, 172, 97, 255);
    let stroke = |a: (f32, f32), b: (f32, f32), width: f32, ink| {
        let a = p(a.0, a.1);
        let b = p(b.0, b.1);
        draw_line(a.x, a.y, b.x, b.y, size * width, ink);
    };
    let face = |a: (f32, f32), b: (f32, f32), d: (f32, f32), ink| {
        draw_triangle(p(a.0, a.1), p(b.0, b.1), p(d.0, d.1), ink)
    };
    let panel = |a, b, d, e, ink| {
        face(a, b, d, ink);
        face(a, d, e, ink);
    };
    if matches!(kind, ToolKind::FieldAdze | ToolKind::RiftPick) {
        stroke((-0.20, 0.35), (0.07, -0.22), 0.10, oak);
        stroke((-0.20, 0.35), (-0.11, 0.16), 0.10, grip);
        stroke((-0.11, 0.16), (-0.20, 0.35), 0.035, binding);
    }
    match kind {
        ToolKind::FieldAdze => {
            face((-0.15, -0.25), (0.25, -0.31), (0.34, -0.14), silver);
            face((-0.15, -0.25), (0.34, -0.14), (0.11, -0.09), dark);
            face((0.07, -0.16), (0.34, -0.14), (0.31, -0.084), silver);
        }
        ToolKind::RiftPick => {
            face((-0.36, -0.015), (-0.09, -0.28), (0.14, -0.29), silver);
            face((-0.36, -0.015), (0.14, -0.29), (0.095, -0.14), dark);
            face((0.06, -0.24), (0.25, -0.23), (0.37, 0.04), silver);
            face((0.06, -0.24), (0.37, 0.04), (0.23, -0.075), dark);
        }
        ToolKind::SiltSpade => {
            let patina = color_u8!(85, 146, 132, 255);
            let edge = color_u8!(166, 204, 179, 255);
            stroke((-0.24, 0.29), (0.09, -0.15), 0.082, oak);
            stroke((-0.23, 0.26), (-0.07, 0.04), 0.026, binding);
            // A looped grip and a dished, asymmetric scoop.
            stroke((-0.36, 0.20), (-0.10, 0.39), 0.062, binding);
            stroke((-0.36, 0.20), (-0.35, 0.32), 0.055, oak);
            stroke((-0.35, 0.32), (-0.21, 0.42), 0.055, oak);
            stroke((-0.21, 0.42), (-0.10, 0.39), 0.055, oak);
            panel(
                (-0.10, -0.21),
                (0.06, -0.39),
                (0.22, -0.40),
                (0.13, -0.23),
                patina,
            );
            panel(
                (0.13, -0.23),
                (0.22, -0.40),
                (0.36, -0.24),
                (0.18, -0.068),
                dark,
            );
            face((-0.10, -0.21), (0.13, -0.23), (0.18, -0.068), patina);
            panel(
                (0.22, -0.40),
                (0.34, -0.32),
                (0.36, -0.24),
                (0.31, -0.26),
                edge,
            );
            stroke((-0.014, -0.038), (0.14, -0.24), 0.073, dark);
            stroke((0.005, -0.062), (0.14, -0.24), 0.024, edge);
        }
        ToolKind::KilnChisel => {
            let copper = color_u8!(182, 104, 65, 255);
            let blade = color_u8!(119, 143, 160, 255);
            let edge = color_u8!(202, 220, 213, 255);
            stroke((-0.25, 0.29), (0.033, -0.047), 0.157, grip);
            stroke((-0.30, 0.25), (-0.20, 0.34), 0.085, copper);
            stroke((-0.29, 0.23), (-0.18, 0.32), 0.025, binding);
            stroke((-0.22, 0.17), (-0.13, 0.24), 0.026, copper);
            stroke((-0.17, 0.11), (-0.08, 0.18), 0.026, copper);
            stroke((-0.12, 0.05), (-0.03, 0.12), 0.026, copper);
            panel(
                (-0.035, -0.082),
                (0.205, -0.36),
                (0.31, -0.41),
                (0.12, -0.10),
                blade,
            );
            panel(
                (0.12, -0.10),
                (0.31, -0.41),
                (0.35, -0.34),
                (0.062, 0.018),
                dark,
            );
            face((0.205, -0.36), (0.31, -0.41), (0.35, -0.34), edge);
            stroke((-0.059, -0.079), (0.067, 0.027), 0.089, copper);
            stroke((-0.058, -0.094), (0.081, 0.023), 0.032, binding);
        }
    }
    if matches!(kind, ToolKind::FieldAdze | ToolKind::RiftPick) {
        let h = p(0.02, -0.13);
        draw_circle(h.x, h.y, size * 0.028, binding);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_rack_tool_can_be_drawn_without_any_materials() {
        let kind = ToolKind::KilnChisel;
        let [draw, refit] = tool_buttons(kind, Some(kind.maximum()), false, false);
        assert_eq!(draw.unwrap().action, Some(TrestleAction::Draw(kind)));
        assert!(refit.is_none());
        assert!(
            tool_buttons(kind, Some(kind.maximum()), true, true)
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn worn_tool_draw_and_paid_refit_are_separate_actions() {
        let kind = ToolKind::SiltSpade;
        for can_pay in [false, true] {
            let fit = can_pay.then_some(TrestleAction::Fit(kind));
            let [draw, refit] = tool_buttons(kind, Some(1), false, can_pay);
            assert_eq!(draw.unwrap().action, Some(TrestleAction::Draw(kind)));
            assert_eq!(refit.unwrap().action, fit);

            let [draw, refit] = tool_buttons(kind, Some(1), true, can_pay);
            assert!(draw.is_none());
            assert_eq!(refit.unwrap().action, fit);

            let [initial_fit, refit] = tool_buttons(kind, None, false, can_pay);
            assert_eq!(initial_fit.unwrap().action, fit);
            assert!(refit.is_none());
        }
    }
}
