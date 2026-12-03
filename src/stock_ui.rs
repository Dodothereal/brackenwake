use std::borrow::Cow;
use std::cell::Cell;

use macroquad::prelude::*;

use crate::Panel;
use crate::inventory::{SLOTS, SpreadMode, StockTransfer};
use crate::storage::CACHE_SLOTS;

const POCKET_CAPACITY: usize = SLOTS + CACHE_SLOTS;
const _: () = assert!(POCKET_CAPACITY <= u8::MAX as usize + 1);
const DOUBLE_CLICK_SECONDS: f64 = 0.32;

#[derive(Clone, Copy)]
pub struct Drag {
    button: MouseButton,
    gather: bool,
    pockets: [u8; POCKET_CAPACITY],
    count: usize,
}

impl Drag {
    fn new(button: MouseButton, pocket: usize, gather: bool) -> Self {
        let mut pockets = [0; POCKET_CAPACITY];
        pockets[0] = pocket as u8;
        Self {
            button,
            gather,
            pockets,
            count: 1,
        }
    }

    pub fn pockets(&self) -> impl Iterator<Item = usize> + '_ {
        self.pockets[..self.count].iter().copied().map(usize::from)
    }

    pub fn mode(&self) -> SpreadMode {
        if self.button == MouseButton::Right {
            SpreadMode::OnePerPocket
        } else {
            SpreadMode::Evenly
        }
    }

    fn visit(&mut self, pocket: Option<usize>) {
        if let Some(pocket) = pocket.filter(|&index| index < POCKET_CAPACITY)
            && !self.pockets().any(|visited| visited == pocket)
        {
            self.pockets[self.count] = pocket as u8;
            self.count += 1;
        }
    }
}

pub enum Action {
    None,
    Pending,
    Click { pocket: usize, split: bool },
    Transfer(usize),
    Belt { pocket: Option<usize>, slot: usize },
    Gather(usize),
    Spread(Drag),
}

#[derive(Clone, Copy)]
enum Notice {
    Rejected(&'static str),
    Moved { count: u16, remaining: u16 },
}

thread_local! {
    static PANEL: Cell<Option<Panel>> = const { Cell::new(None) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static PICKUP: Cell<Option<(usize, f64)>> = const { Cell::new(None) };
    static NOTICE: Cell<Option<(Notice, f64)>> = const { Cell::new(None) };
}

/// A pending gesture belongs to the panel where it began, including fixture identity.
pub fn activate(panel: Option<Panel>) {
    if PANEL.replace(panel) != panel {
        DRAG.set(None);
        PICKUP.set(None);
        NOTICE.set(None);
    }
}

pub fn reject(reason: &'static str) {
    NOTICE.set(Some((Notice::Rejected(reason), get_time() + 2.4)));
}

pub fn report_transfer(transfer: StockTransfer, no_room: &'static str) {
    match transfer {
        StockTransfer::Empty => {}
        StockTransfer::Rejected(reason) => reject(reason),
        StockTransfer::NoRoom => reject(no_room),
        StockTransfer::Moved { count, remaining } => {
            NOTICE.set(Some((Notice::Moved { count, remaining }, get_time() + 2.4)));
        }
    }
}

pub fn notice() -> Option<(Cow<'static, str>, bool)> {
    let (notice, _) = NOTICE.get().filter(|&(_, end)| get_time() < end)?;
    Some(match notice {
        Notice::Rejected(reason) => (reason.into(), true),
        Notice::Moved {
            count,
            remaining: 0,
        } => (format!("Moved {count}").into(), false),
        Notice::Moved { count, remaining } => (
            format!("Moved {count} / {}", count + remaining).into(),
            true,
        ),
    })
}

pub fn visited(pocket: usize) -> bool {
    DRAG.get()
        .is_some_and(|drag| drag.pockets().any(|visited| visited == pocket))
}

pub fn action(hovered: Option<(usize, bool)>, holding: bool, belt: Option<usize>) -> Action {
    let pocket = hovered.map(|(index, _)| index);
    if let Some(mut drag) = DRAG.take() {
        if is_mouse_button_released(drag.button) {
            drag.visit(pocket);
            if drag.count > 1 {
                return Action::Spread(drag);
            }
            if pocket == Some(usize::from(drag.pockets[0])) {
                let pocket = usize::from(drag.pockets[0]);
                return if drag.gather {
                    Action::Gather(pocket)
                } else {
                    Action::Click {
                        pocket,
                        split: drag.button == MouseButton::Right,
                    }
                };
            }
        } else if is_mouse_button_down(drag.button) {
            drag.visit(pocket);
            DRAG.set(Some(drag));
        }
        return Action::Pending;
    }
    if let Some(slot) = belt {
        PICKUP.set(None);
        NOTICE.set(None);
        return Action::Belt { pocket, slot };
    }
    let button = [MouseButton::Left, MouseButton::Right]
        .into_iter()
        .find(|&button| is_mouse_button_pressed(button));
    let Some(button) = button else {
        return Action::None;
    };
    NOTICE.set(None);
    let recent = PICKUP.take();
    let Some((pocket, occupied)) = hovered.filter(|&(index, _)| index < POCKET_CAPACITY) else {
        return Action::None;
    };
    if is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift) {
        return Action::Transfer(pocket);
    }
    let now = get_time();
    let split = button == MouseButton::Right;
    let gather = !split
        && recent.is_some_and(|(previous, when)| {
            previous == pocket && now - when <= DOUBLE_CLICK_SECONDS
        });
    if holding && is_mouse_button_down(button) {
        DRAG.set(Some(Drag::new(button, pocket, gather)));
        Action::Pending
    } else if holding && gather {
        Action::Gather(pocket)
    } else {
        if !split && !holding && occupied {
            PICKUP.set(Some((pocket, now)));
        }
        Action::Click { pocket, split }
    }
}
