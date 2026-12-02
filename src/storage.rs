use crate::inventory::{Inventory, Stack, click_stack, move_stack, valid_stack};
use serde::{Deserialize, Serialize};

pub const CACHE_SLOTS: usize = 16;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    pub slots: [Option<Stack>; CACHE_SLOTS],
}

impl Cache {
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    pub fn valid(&self) -> bool {
        self.slots.iter().flatten().copied().all(valid_stack)
    }

    pub fn click(&mut self, kit: &mut Inventory, slot: usize, split: bool) {
        if let Some(target) = self.slots.get_mut(slot) {
            click_stack(target, &mut kit.cursor, split);
        }
    }

    pub fn take_to_kit(&mut self, kit: &mut Inventory, slot: usize) {
        if let Some(source) = self.slots.get_mut(slot) {
            move_stack(source, &mut kit.slots);
        }
    }

    pub fn store_from_kit(&mut self, kit: &mut Inventory, slot: usize) {
        if let Some(source) = kit.slots.get_mut(slot) {
            move_stack(source, &mut self.slots);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inventory::SLOTS, world::Block};
    use std::collections::HashMap;

    fn empty_kit() -> Inventory {
        Inventory {
            slots: [None; SLOTS],
            selected: 0,
            cursor: None,
        }
    }

    fn stack(block: Block, count: u16) -> Option<Stack> {
        Some(Stack { block, count })
    }

    fn totals(cache: &Cache, kit: &Inventory) -> HashMap<Block, u32> {
        let mut totals = HashMap::new();
        for stack in cache
            .slots
            .iter()
            .chain(&kit.slots)
            .flatten()
            .chain(&kit.cursor)
        {
            *totals.entry(stack.block).or_default() += u32::from(stack.count);
        }
        totals
    }

    #[test]
    fn cache_validates_each_occupied_slot() {
        let mut cache = Cache::default();
        assert!(cache.is_empty());
        assert!(cache.valid());

        let last = CACHE_SLOTS - 1;
        cache.slots[last] = stack(Block::Stone, 64);
        assert!(!cache.is_empty());
        assert!(cache.valid());

        for invalid in [
            stack(Block::Air, 1),
            stack(Block::Anchor, 1),
            stack(Block::Stone, 0),
            stack(Block::Stone, 65),
        ] {
            cache.slots[last] = invalid;
            assert!(!cache.is_empty());
            assert!(!cache.valid());
        }
    }

    #[test]
    fn split_click_conserves_singletons_odd_stacks_and_overflow() {
        let mut cache = Cache::default();
        let mut kit = empty_kit();
        cache.slots[0] = stack(Block::Stone, 5);
        cache.slots[1] = stack(Block::Stone, 63);
        cache.slots[2] = stack(Block::Dirt, 1);
        let before = totals(&cache, &kit);

        cache.click(&mut kit, 0, true);
        assert_eq!(cache.slots[0], stack(Block::Stone, 2));
        assert_eq!(kit.cursor, stack(Block::Stone, 3));
        assert_eq!(totals(&cache, &kit), before);

        cache.click(&mut kit, 1, true);
        cache.click(&mut kit, 1, true);
        cache.click(&mut kit, 2, true);
        assert_eq!(cache.slots[1], stack(Block::Stone, 64));
        assert_eq!(cache.slots[2], stack(Block::Dirt, 1));
        assert_eq!(kit.cursor, stack(Block::Stone, 2));
        assert_eq!(totals(&cache, &kit), before);

        cache.click(&mut kit, 0, false);
        assert_eq!(cache.slots[0], stack(Block::Stone, 4));
        assert_eq!(kit.cursor, None);
        cache.click(&mut kit, 2, true);
        assert_eq!(cache.slots[2], None);
        assert_eq!(kit.cursor, stack(Block::Dirt, 1));
        assert_eq!(totals(&cache, &kit), before);
        assert!(cache.valid());
        assert!(kit.is_valid());
    }

    #[test]
    fn full_endpoints_preserve_transfer_remainders() {
        let mut cache = Cache {
            slots: [stack(Block::Dirt, 64); CACHE_SLOTS],
        };
        let mut kit = Inventory {
            slots: [stack(Block::Dirt, 64); SLOTS],
            cursor: stack(Block::Stone, 3),
            ..empty_kit()
        };
        let cache_slot = CACHE_SLOTS - 1;
        let kit_slot = SLOTS - 1;
        cache.slots[cache_slot] = stack(Block::Stone, 62);
        kit.slots[kit_slot] = stack(Block::Stone, 5);
        let before = totals(&cache, &kit);

        cache.store_from_kit(&mut kit, kit_slot);
        assert_eq!(cache.slots[cache_slot], stack(Block::Stone, 64));
        assert_eq!(kit.slots[kit_slot], stack(Block::Stone, 3));
        assert_eq!(totals(&cache, &kit), before);

        let full_cache = cache.clone();
        let kit_slots = kit.slots;
        cache.store_from_kit(&mut kit, kit_slot);
        assert_eq!(cache, full_cache);
        assert_eq!(kit.slots, kit_slots);

        cache.take_to_kit(&mut kit, cache_slot);
        assert_eq!(kit.slots[kit_slot], stack(Block::Stone, 64));
        assert_eq!(cache.slots[cache_slot], stack(Block::Stone, 3));
        assert_eq!(kit.cursor, stack(Block::Stone, 3));
        assert_eq!(totals(&cache, &kit), before);

        let full_cache = cache.clone();
        let kit_slots = kit.slots;
        cache.take_to_kit(&mut kit, cache_slot);
        assert_eq!(cache, full_cache);
        assert_eq!(kit.slots, kit_slots);
        assert!(cache.valid());
        assert!(kit.is_valid());
    }

    #[test]
    fn transfers_clear_drained_sources_and_ignore_invalid_slots() {
        let mut cache = Cache::default();
        let mut kit = empty_kit();
        kit.slots[SLOTS - 1] = stack(Block::Stone, 64);
        kit.cursor = stack(Block::Dirt, 1);
        let before = totals(&cache, &kit);

        cache.store_from_kit(&mut kit, SLOTS - 1);
        assert_eq!(kit.slots[SLOTS - 1], None);
        assert_eq!(cache.slots[0], stack(Block::Stone, 64));

        cache.click(&mut kit, CACHE_SLOTS, false);
        cache.take_to_kit(&mut kit, CACHE_SLOTS);
        cache.store_from_kit(&mut kit, SLOTS);
        assert_eq!(cache.slots[0], stack(Block::Stone, 64));
        assert_eq!(kit.slots, [None; SLOTS]);
        assert_eq!(kit.cursor, stack(Block::Dirt, 1));

        cache.take_to_kit(&mut kit, 0);
        assert!(cache.is_empty());
        assert_eq!(kit.slots[0], stack(Block::Stone, 64));
        assert_eq!(kit.cursor, stack(Block::Dirt, 1));
        assert_eq!(totals(&cache, &kit), before);
    }
}
