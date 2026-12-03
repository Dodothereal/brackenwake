use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::world::{Block, Pos};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ToolKind {
    FieldAdze,
    RiftPick,
    SiltSpade,
    KilnChisel,
}

impl ToolKind {
    pub const ALL: [Self; 4] = [
        Self::FieldAdze,
        Self::RiftPick,
        Self::SiltSpade,
        Self::KilnChisel,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::FieldAdze => "Field Adze",
            Self::RiftPick => "Rift Pick",
            Self::SiltSpade => "Silt Spade",
            Self::KilnChisel => "Kiln Chisel",
        }
    }

    pub fn cost(self) -> &'static [(Block, u16)] {
        match self {
            Self::FieldAdze => &[(Block::Boards, 2), (Block::Stone, 3)],
            Self::RiftPick => &[(Block::Boards, 2), (Block::Basalt, 3), (Block::Ember, 1)],
            Self::SiltSpade => &[(Block::Boards, 2), (Block::Slate, 2)],
            Self::KilnChisel => &[(Block::Boards, 1), (Block::Basalt, 2), (Block::Brick, 2)],
        }
    }

    pub fn maximum(self) -> u16 {
        match self {
            Self::FieldAdze => 48,
            Self::RiftPick => 80,
            Self::SiltSpade => 56,
            Self::KilnChisel => 64,
        }
    }

    fn collection_multiplier(self, block: Block) -> Option<f32> {
        use Block::*;

        match (self, block) {
            (Self::FieldAdze, Leaves | Bloom | Grass | Log | Boards | ReedMat) => Some(0.45),
            // Brick retains its original pick speed and wear alongside the chisel.
            (
                Self::RiftPick,
                Chalk | Brick | Slate | Stone | Ember | Basalt | Crystal | RiftPaver | CopperFacet,
            ) => Some(0.40),
            (Self::SiltSpade, Dirt | Sand | Clay) => Some(0.38),
            (Self::KilnChisel, Brick | Glaze | CinderBrick | MarbledBrick | ChalkMosaic) => {
                Some(0.30)
            }
            _ => None,
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Equipment {
    installed: Option<(ToolKind, u16)>,
    bare_hands: bool,
    #[serde(default)]
    rack: BTreeMap<ToolKind, u16>,
}

impl Equipment {
    pub fn equipped(&self) -> Option<(ToolKind, u16)> {
        self.installed.filter(|_| !self.bare_hands)
    }

    pub fn installed(&self) -> Option<(ToolKind, u16)> {
        self.installed
    }

    /// Remaining uses for a tool on the belt or in the rack.
    pub fn durability(&self, kind: ToolKind) -> Option<u16> {
        self.installed
            .filter(|&(installed, _)| installed == kind)
            .map(|(_, life)| life)
            .or_else(|| self.rack.get(&kind).copied())
    }

    /// Fit a new tool at full durability after the caller pays for fitting.
    pub fn equip(&mut self, kind: ToolKind) {
        self.install(kind, kind.maximum());
    }

    /// Put an owned tool in hand with its current durability.
    pub fn select(&mut self, kind: ToolKind) -> bool {
        let Some(life) = self.durability(kind) else {
            return false;
        };
        self.install(kind, life);
        true
    }

    fn install(&mut self, kind: ToolKind, life: u16) {
        self.rack.remove(&kind);
        if let Some((previous, life)) = self.installed.replace((kind, life))
            && previous != kind
        {
            self.rack.insert(previous, life);
        }
        self.bare_hands = false;
    }

    pub fn toggle(&mut self) {
        if self.installed.is_some() {
            self.bare_hands = !self.bare_hands;
        }
    }

    /// Validate equipment loaded from a save.
    pub fn valid(&self) -> bool {
        let belt_is_valid = match self.installed {
            Some((kind, life)) => {
                (1..=kind.maximum()).contains(&life) && !self.rack.contains_key(&kind)
            }
            None => !self.bare_hands,
        };
        belt_is_valid
            && self
                .rack
                .iter()
                .all(|(kind, &life)| (1..=kind.maximum()).contains(&life))
    }

    /// Charge one use after a successful collection and report a tool that broke.
    pub fn spend_use(&mut self, block: Block) -> Option<ToolKind> {
        let (kind, remaining) = self.equipped()?;
        kind.collection_multiplier(block)?;
        let remaining = remaining.checked_sub(1)?;
        self.installed = (remaining > 0).then_some((kind, remaining));
        (remaining == 0).then_some(kind)
    }

    pub fn seconds_to_collect(&self, block: Block) -> f32 {
        let multiplier = self
            .equipped()
            .and_then(|(kind, _)| kind.collection_multiplier(block))
            .unwrap_or(1.0);
        hand_collection_seconds(block) * multiplier
    }
}

/// The caller checks whether the target can be collected.
fn hand_collection_seconds(block: Block) -> f32 {
    match block {
        Block::Leaves | Block::Bloom => 0.20,
        Block::Grass | Block::Dirt | Block::Sand => 0.25,
        Block::Log | Block::Boards | Block::ReedMat => 0.30,
        Block::Clay => 0.36,
        Block::Chalk | Block::Brick | Block::Slate | Block::ChalkMosaic | Block::MarbledBrick => {
            0.75
        }
        Block::Stone | Block::Gate | Block::CopperFacet => 0.90,
        Block::Ember => 1.20,
        Block::Basalt | Block::RiftPaver => 1.40,
        Block::Crystal => 1.60,
        _ => 0.45,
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
            (ToolKind::SiltSpade, Block::Clay, Block::Brick),
            (ToolKind::KilnChisel, Block::CinderBrick, Block::Clay),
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
    fn specializations_preserve_legacy_rates_and_accelerate_their_own_materials() {
        use Block::*;
        use ToolKind::*;

        let cases: [(ToolKind, f32, &[Block]); 4] = [
            (
                FieldAdze,
                0.45,
                &[Leaves, Bloom, Grass, Log, Boards, ReedMat],
            ),
            (
                RiftPick,
                0.40,
                &[
                    Chalk,
                    Brick,
                    Slate,
                    Stone,
                    Ember,
                    Basalt,
                    Crystal,
                    RiftPaver,
                    CopperFacet,
                ],
            ),
            (SiltSpade, 0.38, &[Dirt, Sand, Clay]),
            (
                KilnChisel,
                0.30,
                &[Brick, Glaze, CinderBrick, MarbledBrick, ChalkMosaic],
            ),
        ];
        let hands = Equipment::default();
        let mut equipment = Equipment::default();
        for (kind, multiplier, materials) in cases {
            equipment.equip(kind);
            for block in Block::ALL {
                let speed = hands.seconds_to_collect(block);
                let before = equipment.durability(kind).unwrap();
                let (expected, wear) = if materials.contains(&block) {
                    (speed * multiplier, 1)
                } else {
                    (speed, 0)
                };
                assert_eq!(
                    equipment.seconds_to_collect(block),
                    expected,
                    "{kind:?} on {block:?}"
                );
                assert_eq!(equipment.spend_use(block), None);
                assert_eq!(equipment.durability(kind), Some(before - wear));
            }
        }
    }

    #[test]
    fn legacy_equipment_json_loads_with_an_empty_rack_and_unchanged_tags() {
        use ToolKind::*;

        for (kind, tag) in [(FieldAdze, "FieldAdze"), (RiftPick, "RiftPick")] {
            let old = format!(r#"{{"installed":["{tag}",19],"bare_hands":true}}"#);
            let mut equipment: Equipment = serde_json::from_str(&old).unwrap();
            assert!(equipment.valid());
            assert!(equipment.rack.is_empty());
            assert_eq!(equipment.equipped(), None);
            assert_eq!(equipment.durability(kind), Some(19));
            assert!(equipment.select(kind));
            assert_eq!(equipment.equipped(), Some((kind, 19)));
            assert_eq!(
                serde_json::to_value(&equipment).unwrap()["installed"][0],
                tag
            );
        }

        let empty: Equipment =
            serde_json::from_str(r#"{"installed":null,"bare_hands":false}"#).unwrap();
        assert!(empty.valid());
        assert!(
            ToolKind::ALL
                .into_iter()
                .all(|kind| empty.durability(kind).is_none())
        );
    }

    #[test]
    fn rack_round_trips_worn_and_full_tools_and_refit_updates_only_its_tool() {
        use ToolKind::*;

        let mut equipment = Equipment::default();
        equipment.equip(FieldAdze);
        equipment.spend_use(Block::Log);
        equipment.equip(RiftPick);
        equipment.equip(SiltSpade);
        equipment.spend_use(Block::Dirt);
        equipment.toggle();
        assert!(!equipment.select(KilnChisel));
        assert_eq!(equipment.equipped(), None);

        let save = serde_json::to_string(&equipment).unwrap();
        let mut restored: Equipment = serde_json::from_str(&save).unwrap();
        assert!(restored.valid());
        assert_eq!(restored.installed(), Some((SiltSpade, 55)));
        assert_eq!(restored.equipped(), None);
        assert_eq!(restored.durability(FieldAdze), Some(47));
        assert_eq!(restored.durability(RiftPick), Some(80));

        assert!(restored.select(RiftPick));
        assert_eq!(restored.equipped(), Some((RiftPick, 80)));
        assert!(restored.select(FieldAdze));
        assert_eq!(restored.equipped(), Some((FieldAdze, 47)));
        assert!(restored.select(SiltSpade));
        assert_eq!(restored.equipped(), Some((SiltSpade, 55)));
        restored.equip(FieldAdze);
        assert_eq!(restored.equipped(), Some((FieldAdze, 48)));
        assert!(restored.select(SiltSpade));
        assert_eq!(restored.equipped(), Some((SiltSpade, 55)));
        assert!(restored.select(FieldAdze));
        assert_eq!(restored.equipped(), Some((FieldAdze, 48)));
        assert!(restored.valid());
    }

    #[test]
    fn broken_tool_leaves_rack_intact_and_cannot_be_drawn() {
        let mut equipment = Equipment::default();
        equipment.equip(ToolKind::KilnChisel);
        equipment.install(ToolKind::SiltSpade, 1);
        assert_eq!(equipment.spend_use(Block::Sand), Some(ToolKind::SiltSpade));
        assert!(!equipment.select(ToolKind::SiltSpade));
        assert_eq!(equipment.installed(), None);
        assert_eq!(equipment.durability(ToolKind::KilnChisel), Some(64));
        assert!(equipment.valid());
        assert!(equipment.select(ToolKind::KilnChisel));
        assert_eq!(equipment.equipped(), Some((ToolKind::KilnChisel, 64)));
    }

    #[test]
    fn validation_rejects_bad_rack_durability_and_a_duplicate_belt_tool() {
        let mut equipment = Equipment::default();
        equipment.equip(ToolKind::FieldAdze);
        for invalid in [0, ToolKind::KilnChisel.maximum() + 1] {
            equipment.rack.insert(ToolKind::KilnChisel, invalid);
            assert!(!equipment.valid());
        }
        equipment.rack.clear();
        equipment.rack.insert(ToolKind::FieldAdze, 1);
        assert!(!equipment.valid());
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
            let mut probe = restored.clone();
            probe.equip(kind);
            assert!(probe.valid());
            for invalid in [0, kind.maximum() + 1] {
                probe.installed = Some((kind, invalid));
                assert!(!probe.valid());
            }
        }
        restored.installed = None;
        restored.bare_hands = true;
        assert!(!restored.valid());
    }
}
