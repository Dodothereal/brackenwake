use macroquad::prelude::*;

pub enum Action {
    Wait,
    Retry,
    Continue,
    Discard,
}

pub fn dialog() -> Action {
    let viewport = vec2(screen_width(), screen_height());
    draw_rectangle(0.0, 0.0, viewport.x, viewport.y, color_u8!(4, 12, 9, 185));
    let scale = (viewport.x / 590.0)
        .min(viewport.y / 250.0)
        .clamp(0.18, 1.0);
    let extent = vec2(522.0, 191.0) * scale;
    let origin = (viewport - extent) * 0.5;
    let point = |x, y| origin + vec2(x, y) * scale;
    let amber = color_u8!(237, 177, 108, 255);
    let paper = color_u8!(248, 233, 201, 255);
    draw_rectangle(
        origin.x,
        origin.y,
        extent.x,
        extent.y,
        color_u8!(16, 29, 23, 255),
    );
    draw_rectangle_lines(origin.x, origin.y, extent.x, extent.y, scale, amber);

    let ink = |text, x, y, size, color| {
        let p = point(x, y);
        draw_text_ex(
            text,
            p.x,
            p.y,
            TextParams {
                font_size: size,
                font_scale: scale,
                color,
                ..Default::default()
            },
        );
    };
    ink("Could not save expedition", 22.0, 47.0, 27, paper);
    ink(
        "Your latest progress is still in this window.",
        22.0,
        81.0,
        17,
        paper,
    );
    ink(
        "Check the save destination, then retry.",
        22.0,
        106.0,
        17,
        paper,
    );

    let mut action = if is_key_pressed(KeyCode::Escape) {
        Action::Continue
    } else if is_key_pressed(KeyCode::Enter) {
        Action::Retry
    } else {
        Action::Wait
    };
    let mouse = Vec2::from(mouse_position());
    for (x, width, caption, color, on_click) in [
        (22.0, 143.0, "Retry and close", amber, Action::Retry),
        (174.0, 143.0, "Keep playing", paper, Action::Continue),
        (
            326.0,
            173.0,
            "Discard and close",
            color_u8!(249, 160, 142, 255),
            Action::Discard,
        ),
    ] {
        let start = point(x, 131.0);
        let r = Rect::new(start.x, start.y, width * scale, 37.0 * scale);
        let hover = r.contains(mouse);
        let backing = if hover {
            color_u8!(49, 63, 46, 255)
        } else {
            color_u8!(23, 39, 31, 255)
        };
        draw_rectangle(r.x, r.y, r.w, r.h, backing);
        draw_rectangle_lines(r.x, r.y, r.w, r.h, scale, color);
        ink(caption, x + 12.0, 155.0, 16, color);
        if hover && is_mouse_button_pressed(MouseButton::Left) {
            action = on_click;
        }
    }
    action
}
