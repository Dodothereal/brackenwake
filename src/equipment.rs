use serde::{Deserialize, Serialize};

use crate::world::{Block, Pos};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolKind {
    FieldAdze,
    RiftPick,
}

impl ToolKind {
    pub const ALL: [Self; 2] = [Self::FieldAdze, Self::RiftPick];

    pub fn name(self) -> &'static str {
        match self {
            Self::FieldAdze => "Field Adze",
            Self::RiftPick => "Rift Pick",
        }
    }

    pub fn cost(self) -> &'static [(Block, u16)] {
        match self {
            Self::FieldAdze => &[(Block::Boards, 2), (Block::Stone, 3)],
            Self::RiftPick => &[(Block::Boards, 2), (Block::Basalt, 3), (Block::Ember, 1)],
        }
    }

    pub fn maximum(self) -> u16 {
        match self {
            Self::FieldAdze => 48,
            Self::RiftPick => 80,
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Equipment {
    installed: Option<(ToolKind, u16)>,
    bare_hands: bool,
}

impl Equipment {
    pub fn equipped(&self) -> Option<(ToolKind, u16)> {
        self.installed.filter(|_| !self.bare_hands)
    }

    pub fn installed(&self) -> Option<(ToolKind, u16)> {
        self.installed
    }

    pub fn equip(&mut self, kind: ToolKind) {
        self.installed = Some((kind, kind.maximum()));
        self.bare_hands = false;
    }

    pub fn toggle(&mut self) {
        if self.installed.is_some() {
            self.bare_hands = !self.bare_hands;
        }
    }

    /// Validate equipment loaded from a save.
    pub fn valid(&self) -> bool {
        match self.installed {
            Some((kind, remaining)) => (1..=kind.maximum()).contains(&remaining),
            None => !self.bare_hands,
        }
    }

    /// Charge one use after a successful collection and report a tool that broke.
    pub fn spend_use(&mut self, block: Block) -> Option<ToolKind> {
        let (kind, remaining) = self.equipped()?;
        if Some(kind) != collection_profile(block).1 {
            return None;
        }

        let remaining = remaining.checked_sub(1)?;
        self.installed = (remaining > 0).then_some((kind, remaining));
        (remaining == 0).then_some(kind)
    }

    pub fn seconds_to_collect(&self, block: Block) -> f32 {
        let (seconds, preferred) = collection_profile(block);
        match self.equipped().map(|(kind, _)| kind) {
            Some(ToolKind::FieldAdze) if preferred == Some(ToolKind::FieldAdze) => seconds * 0.45,
            Some(ToolKind::RiftPick) if preferred == Some(ToolKind::RiftPick) => seconds * 0.40,
            _ => seconds,
        }
    }
}

/// Base hand time and the tool that can speed up collection. The caller checks
/// whether the target can be collected.
fn collection_profile(block: Block) -> (f32, Option<ToolKind>) {
    use ToolKind::{FieldAdze, RiftPick};

    match block {
        Block::Leaves | Block::Bloom => (0.20, Some(FieldAdze)),
        Block::Grass => (0.25, Some(FieldAdze)),
        Block::Log | Block::Boards => (0.30, Some(FieldAdze)),
        Block::Dirt | Block::Sand => (0.25, None),
        Block::Clay => (0.36, None),
        Block::Chalk | Block::Brick | Block::Slate => (0.75, Some(RiftPick)),
        Block::Stone => (0.90, Some(RiftPick)),
        Block::Ember => (1.20, Some(RiftPick)),
        Block::Basalt => (1.40, Some(RiftPick)),
        Block::Crystal => (1.60, Some(RiftPick)),
        Block::Gate => (0.90, None),
        _ => (0.45, None),
    }
}

#[derive(Default)]
pub struct Mining {
    target: Option<(Pos, Block)>,
    progress: f64,
}

impl Mining {
    /// Accumulate work at the current collection speed. A new target starts fresh.
    pub fn advance(&mut self, pos: Pos, block: Block, dt: f32, required: f32) -> bool {
        let target = Some((pos, block));
        if self.target != target {
            self.target = target;
            self.progress = 0.0;
        }
        if !dt.is_finite() || dt <= 0.0 || !required.is_finite() || required <= 0.0 {
            return false;
        }

        self.progress += f64::from(dt) / f64::from(required);
        if self.fraction() < 1.0 {
            return false;
        }

        self.reset();
        true
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn fraction(&self) -> f32 {
        self.progress as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: Pos = [3, 12, -2];

    #[test]
    fn mining_accumulates_work_at_current_speed_and_resets_on_completion() {
        let mut mining = Mining::default();
        assert!(!mining.advance(TARGET, Block::Log, 0.10, 0.30));
        assert!(!mining.advance(TARGET, Block::Log, 0.05, 0.15));
        assert!((mining.fraction() - 2.0 / 3.0).abs() < 1e-6);
        assert!(mining.advance(TARGET, Block::Log, 0.10, 0.15));
        assert_eq!(mining.fraction(), 0.0);
        assert!(!mining.advance(TARGET, Block::Log, 0.05, 0.15));
    }

    #[test]
    fn moving_aim_replacing_the_block_and_releasing_each_reset_progress() {
        let mut mining = Mining::default();
        let other = [4, 12, -2];
        assert!(!mining.advance(TARGET, Block::Stone, 0.75, 1.0));
        assert!(!mining.advance(other, Block::Stone, 0.25, 1.0));
        assert_eq!(mining.fraction(), 0.25);
        assert!(!mining.advance(other, Block::Basalt, 0.125, 1.0));
        assert_eq!(mining.fraction(), 0.125);
        mining.reset();
        assert_eq!(mining.fraction(), 0.0);
        assert!(!mining.advance(other, Block::Basalt, 0.125, 1.0));
        assert_eq!(mining.fraction(), 0.125);
    }

    #[test]
    fn invalid_timing_cannot_complete_or_poison_mining() {
        let mut mining = Mining::default();
        assert!(!mining.advance(TARGET, Block::Stone, 0.5, 1.0));
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(!mining.advance(TARGET, Block::Stone, invalid, 1.0));
            assert!(!mining.advance(TARGET, Block::Stone, 0.5, invalid));
        }
        assert_eq!(mining.fraction(), 0.5);
        assert!(mining.advance(TARGET, Block::Stone, 0.5, 1.0));
    }

    #[test]
    fn only_active_matching_tools_wear_and_breakage_clears_the_slot() {
        let mut equipment = Equipment::default();
        equipment.toggle();
        assert!(equipment.valid());

        for (kind, matching, mismatched) in [
            (ToolKind::FieldAdze, Block::Log, Block::Basalt),
            (ToolKind::RiftPick, Block::Basalt, Block::Log),
        ] {
            let hand_time = equipment.seconds_to_collect(matching);
            let mismatched_time = equipment.seconds_to_collect(mismatched);
            equipment.equip(kind);
            assert_eq!(equipment.equipped(), Some((kind, kind.maximum())));
            assert!(equipment.seconds_to_collect(matching) < hand_time);
            assert_eq!(equipment.seconds_to_collect(mismatched), mismatched_time);
            assert_eq!(equipment.spend_use(mismatched), None);

            equipment.toggle();
            assert_eq!(equipment.equipped(), None);
            assert_eq!(equipment.seconds_to_collect(matching), hand_time);
            assert_eq!(equipment.spend_use(matching), None);
            assert_eq!(equipment.installed(), Some((kind, kind.maximum())));
            equipment.toggle();

            for remaining in (2..=kind.maximum()).rev() {
                assert_eq!(equipment.spend_use(matching), None);
                assert_eq!(equipment.equipped(), Some((kind, remaining - 1)));
            }
            assert_eq!(equipment.spend_use(matching), Some(kind));
            assert_eq!(equipment.installed(), None);
            assert_eq!(equipment.seconds_to_collect(matching), hand_time);
            assert!(equipment.valid());
        }
    }

    #[test]
    fn save_round_trip_preserves_stowed_tool_and_validation_rejects_bad_durability() {
        let mut equipment = Equipment::default();
        equipment.equip(ToolKind::RiftPick);
        equipment.spend_use(Block::Stone);
        equipment.toggle();
        let save = serde_json::to_string(&equipment).unwrap();
        let mut restored: Equipment = serde_json::from_str(&save).unwrap();
        assert!(restored.valid());
        assert_eq!(restored.installed(), equipment.installed());
        assert_eq!(restored.equipped(), None);

        for kind in ToolKind::ALL {
            restored.equip(kind);
            assert!(restored.valid());
            for invalid in [0, kind.maximum() + 1] {
                restored.installed = Some((kind, invalid));
                assert!(!restored.valid());
            }
        }
        restored.installed = None;
        restored.bare_hands = true;
        assert!(!restored.valid());
    }
}
