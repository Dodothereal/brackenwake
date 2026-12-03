use crate::inventory::{
    BELT, Inventory, SLOTS, SpreadMode, Stack, StockTransfer, click_stack, gather_stack,
    move_stack, spread_stack, valid_stack,
};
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

    pub fn take_to_kit(&mut self, kit: &mut Inventory, slot: usize) -> StockTransfer {
        self.slots
            .get_mut(slot)
            .map_or(StockTransfer::Empty, |source| {
                move_stack(source, &mut kit.slots)
            })
    }

    pub fn store_from_kit(&mut self, kit: &mut Inventory, slot: usize) -> StockTransfer {
        kit.slots
            .get_mut(slot)
            .map_or(StockTransfer::Empty, |source| {
                move_stack(source, &mut self.slots)
            })
    }

    pub fn spread(
        &mut self,
        kit: &mut Inventory,
        visited: impl IntoIterator<Item = usize>,
        mode: SpreadMode,
    ) {
        let mut pockets = [None; SLOTS + CACHE_SLOTS];
        pockets[..SLOTS].copy_from_slice(&kit.slots);
        pockets[SLOTS..].copy_from_slice(&self.slots);
        spread_stack(&mut pockets, &mut kit.cursor, visited, mode);
        kit.slots.copy_from_slice(&pockets[..SLOTS]);
        self.slots.copy_from_slice(&pockets[SLOTS..]);
    }

    pub fn collect_held(&mut self, kit: &mut Inventory, from_cache: bool) {
        let kit_slots = &mut kit.slots[..];
        let cache_slots = &mut self.slots[..];
        let sections = if from_cache {
            [cache_slots, kit_slots]
        } else {
            [kit_slots, cache_slots]
        };
        for slots in sections {
            gather_stack(&mut kit.cursor, slots);
        }
    }

    pub fn swap_with_belt(&mut self, kit: &mut Inventory, pocket: usize, slot: usize) {
        if let (Some(cache), Some(belt)) =
            (self.slots.get_mut(pocket), kit.slots[..BELT].get_mut(slot))
        {
            std::mem::swap(cache, belt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Block;
    use std::collections::HashMap;

    fn empty_kit() -> Inventory {
        Inventory::default()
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
    fn cross_panel_actions_conserve_material_with_full_and_incompatible_pockets() {
        let mut cache = Cache::default();
        let mut kit = empty_kit();
        kit.cursor = stack(Block::Boards, 12);
        kit.slots[2] = stack(Block::Slate, 18);
        cache.slots[0] = stack(Block::Boards, 63);
        cache.slots[1] = stack(Block::Boards, 64);
        let before = totals(&cache, &kit);
        cache.spread(
            &mut kit,
            [SLOTS, 8, 2, SLOTS + 1, SLOTS + 2, 8, 999],
            SpreadMode::Evenly,
        );
        assert_eq!(kit.slots[8], stack(Block::Boards, 6));
        assert_eq!(cache.slots[0], stack(Block::Boards, 64));
        assert_eq!(cache.slots[2], stack(Block::Boards, 5));
        assert_eq!(kit.cursor, None);

        cache.click(&mut kit, 2, false);
        cache.collect_held(&mut kit, true);
        assert_eq!(kit.cursor, stack(Block::Boards, 64));
        assert_eq!(cache.slots[0], stack(Block::Boards, 5));
        assert_eq!(kit.slots[8], stack(Block::Boards, 6));
        cache.swap_with_belt(&mut kit, 0, 2);
        assert_eq!(cache.slots[0], stack(Block::Slate, 18));
        assert_eq!(kit.slots[2], stack(Block::Boards, 5));
        assert_eq!(totals(&cache, &kit), before);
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
        let mut kit = empty_kit();
        kit.slots.fill(stack(Block::Dirt, 64));
        kit.cursor = stack(Block::Stone, 3);
        let cache_slot = CACHE_SLOTS - 1;
        let kit_slot = SLOTS - 1;
        cache.slots[cache_slot] = stack(Block::Stone, 62);
        kit.slots[kit_slot] = stack(Block::Stone, 5);
        let before = totals(&cache, &kit);

        assert_eq!(
            cache.store_from_kit(&mut kit, kit_slot),
            StockTransfer::Moved {
                count: 2,
                remaining: 3
            },
        );
        assert_eq!(cache.slots[cache_slot], stack(Block::Stone, 64));
        assert_eq!(kit.slots[kit_slot], stack(Block::Stone, 3));
        assert_eq!(totals(&cache, &kit), before);

        let full_cache = cache.clone();
        let kit_slots = kit.slots;
        assert_eq!(
            cache.store_from_kit(&mut kit, kit_slot),
            StockTransfer::NoRoom,
        );
        assert_eq!(cache, full_cache);
        assert_eq!(kit.slots, kit_slots);

        assert_eq!(
            cache.take_to_kit(&mut kit, cache_slot),
            StockTransfer::Moved {
                count: 61,
                remaining: 3
            },
        );
        assert_eq!(kit.slots[kit_slot], stack(Block::Stone, 64));
        assert_eq!(cache.slots[cache_slot], stack(Block::Stone, 3));
        assert_eq!(kit.cursor, stack(Block::Stone, 3));
        assert_eq!(totals(&cache, &kit), before);

        let full_cache = cache.clone();
        let kit_slots = kit.slots;
        assert_eq!(
            cache.take_to_kit(&mut kit, cache_slot),
            StockTransfer::NoRoom,
        );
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
