use crate::world::Block;
use serde::{Deserialize, Serialize};

pub const BELT: usize = 8;
pub const SLOTS: usize = 32;
const MAX_STACK: u16 = 64;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stack {
    pub block: Block,
    pub count: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inventory {
    pub slots: [Option<Stack>; SLOTS],
    pub selected: usize,
    pub cursor: Option<Stack>,
}

pub struct Recipe {
    pub name: &'static str,
    pub inputs: &'static [(Block, u16)],
    pub output: Stack,
}

pub const RECIPES: &[Recipe] = &[
    Recipe {
        name: "Saw boards",
        inputs: &[(Block::Log, 1)],
        output: Stack {
            block: Block::Boards,
            count: 4,
        },
    },
    Recipe {
        name: "Cut slate",
        inputs: &[(Block::Stone, 2)],
        output: Stack {
            block: Block::Slate,
            count: 2,
        },
    },
    Recipe {
        name: "Fire bricks",
        inputs: &[(Block::Clay, 2), (Block::Log, 1)],
        output: Stack {
            block: Block::Brick,
            count: 4,
        },
    },
    Recipe {
        name: "Make a lamp",
        inputs: &[(Block::Boards, 1), (Block::Ember, 1)],
        output: Stack {
            block: Block::Lamp,
            count: 1,
        },
    },
    Recipe {
        name: "Assemble a waypost",
        inputs: &[(Block::Log, 1), (Block::Boards, 4), (Block::Stone, 2)],
        output: Stack {
            block: Block::Gate,
            count: 1,
        },
    },
    Recipe {
        name: "Build a trestle",
        inputs: &[(Block::Boards, 6), (Block::Stone, 2)],
        output: Stack {
            block: Block::Trestle,
            count: 1,
        },
    },
    Recipe {
        name: "Join a supply cache",
        inputs: &[(Block::Boards, 5), (Block::Stone, 2)],
        output: Stack {
            block: Block::Cache,
            count: 1,
        },
    },
    Recipe {
        name: "Build copper runways",
        inputs: &[(Block::Boards, 2), (Block::Slate, 1)],
        output: Stack {
            block: Block::Runway,
            count: 2,
        },
    },
    Recipe {
        name: "Assemble a draft kiln",
        inputs: &[(Block::Stone, 4), (Block::Brick, 2), (Block::Lamp, 1)],
        output: Stack {
            block: Block::Kiln,
            count: 1,
        },
    },
];

impl Inventory {
    pub fn starter() -> Self {
        let mut inventory = Self {
            slots: [None; SLOTS],
            selected: 0,
            cursor: None,
        };
        inventory.insert(Block::Boards, 16);
        inventory.insert(Block::Stone, 12);
        inventory.insert(Block::Lamp, 4);
        inventory
    }

    pub fn selected(&self) -> Option<Stack> {
        self.slots[..BELT].get(self.selected).copied().flatten()
    }

    /// Add to matching stacks first and return the unplaced quantity.
    pub fn insert(&mut self, block: Block, count: u16) -> u16 {
        insert_into(&mut self.slots, block, count)
    }

    pub fn consume_selected(&mut self) -> Option<Block> {
        let slot = self.slots[..BELT].get_mut(self.selected)?;
        let stack = (*slot)?;
        *slot = stack_with_count(stack.block, stack.count.checked_sub(1)?);
        Some(stack.block)
    }

    /// A split click takes the larger half or adds one held block to a compatible slot.
    pub fn click(&mut self, slot: usize, split: bool) {
        let Some(target) = self.slots.get_mut(slot) else {
            return;
        };

        click_stack(target, &mut self.cursor, split);
    }

    /// Move to the opposite section, keeping any remainder in its source slot.
    pub fn quick_move(&mut self, slot: usize) {
        let (belt, pack) = self.slots.split_at_mut(BELT);
        let (section, destination, index) = if slot < BELT {
            (belt, pack, slot)
        } else {
            (pack, belt, slot - BELT)
        };
        if let Some(source) = section.get_mut(index) {
            move_stack(source, destination);
        }
    }

    /// Craft one batch using the inventory slots for both ingredients and output.
    pub fn craft(&mut self, recipe: &Recipe) -> bool {
        let Some(slots) = self.crafted_slots(recipe) else {
            return false;
        };
        self.slots = slots;
        true
    }

    pub fn can_craft(&self, recipe: &Recipe) -> bool {
        self.crafted_slots(recipe).is_some()
    }

    pub fn can_pay(&self, cost: &[(Block, u16)]) -> bool {
        self.spent_slots(cost).is_some()
    }

    pub fn pay(&mut self, cost: &[(Block, u16)]) -> bool {
        let Some(slots) = self.spent_slots(cost) else {
            return false;
        };
        self.slots = slots;
        true
    }

    pub fn is_valid(&self) -> bool {
        self.selected < BELT
            && self
                .slots
                .iter()
                .chain(std::iter::once(&self.cursor))
                .flatten()
                .copied()
                .all(valid_stack)
    }

    fn crafted_slots(&self, recipe: &Recipe) -> Option<[Option<Stack>; SLOTS]> {
        let mut slots = self.spent_slots(recipe.inputs)?;
        let Stack { block, count } = recipe.output;
        (count > 0 && insert_into(&mut slots, block, count) == 0).then_some(slots)
    }

    fn spent_slots(&self, cost: &[(Block, u16)]) -> Option<[Option<Stack>; SLOTS]> {
        let mut slots = self.slots;
        for &(block, mut count) in cost {
            if matches!(block, Block::Air | Block::Anchor) || count == 0 {
                return None;
            }
            // Drain the smallest stacks first to free as many slots as possible.
            // Prefer the pack when equally sized stacks are available.
            while count > 0 {
                let (index, stack) = slots
                    .iter()
                    .enumerate()
                    .filter_map(|(index, slot)| {
                        slot.filter(|stack| stack.block == block && stack.count > 0)
                            .map(|stack| (index, stack))
                    })
                    .min_by_key(|(index, stack)| (stack.count, *index < BELT))?;
                let used = count.min(stack.count);
                slots[index] = stack_with_count(block, stack.count - used);
                count -= used;
            }
        }
        Some(slots)
    }
}

pub(crate) fn valid_stack(stack: Stack) -> bool {
    !matches!(stack.block, Block::Air | Block::Anchor) && (1..=MAX_STACK).contains(&stack.count)
}

pub(crate) fn move_stack(source: &mut Option<Stack>, destination: &mut [Option<Stack>]) {
    if let Some(stack) = *source {
        let remaining = insert_into(destination, stack.block, stack.count);
        *source = stack_with_count(stack.block, remaining);
    }
}

pub(crate) fn click_stack(target: &mut Option<Stack>, cursor: &mut Option<Stack>, split: bool) {
    match (*cursor, *target) {
        (None, Some(stack)) if split => {
            let taken = stack.count.div_ceil(2);
            *cursor = stack_with_count(stack.block, taken);
            *target = stack_with_count(stack.block, stack.count - taken);
        }
        (Some(held), placed) if placed.is_none_or(|stack| stack.block == held.block) => {
            let amount = if split { held.count.min(1) } else { held.count };
            let remaining = insert_into(std::slice::from_mut(target), held.block, amount);
            *cursor = stack_with_count(held.block, held.count - (amount - remaining));
        }
        _ if !split => std::mem::swap(cursor, target),
        _ => {}
    }
}

fn stack_with_count(block: Block, count: u16) -> Option<Stack> {
    (count > 0).then_some(Stack { block, count })
}

pub(crate) fn insert_into(slots: &mut [Option<Stack>], block: Block, mut remaining: u16) -> u16 {
    if matches!(block, Block::Air | Block::Anchor) || remaining == 0 {
        return remaining;
    }

    for stack in slots
        .iter_mut()
        .flatten()
        .filter(|stack| stack.block == block)
    {
        let added = remaining.min(MAX_STACK.saturating_sub(stack.count));
        stack.count += added;
        remaining -= added;
        if remaining == 0 {
            return 0;
        }
    }

    for slot in slots.iter_mut().filter(|slot| slot.is_none()) {
        let added = remaining.min(MAX_STACK);
        *slot = Some(Stack {
            block,
            count: added,
        });
        remaining -= added;
        if remaining == 0 {
            break;
        }
    }
    remaining
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Inventory {
        Inventory {
            slots: [None; SLOTS],
            selected: 0,
            cursor: None,
        }
    }

    fn stack(block: Block, count: u16) -> Option<Stack> {
        Some(Stack { block, count })
    }

    fn recipe_for(block: Block) -> &'static Recipe {
        RECIPES
            .iter()
            .find(|recipe| recipe.output.block == block)
            .unwrap()
    }

    #[test]
    fn splits_odd_stacks_and_keeps_merge_overflow_on_cursor() {
        let mut inventory = empty();
        inventory.slots[0] = stack(Block::Boards, 5);
        inventory.slots[2] = stack(Block::Boards, MAX_STACK - 1);
        inventory.slots[3] = stack(Block::Stone, 2);

        inventory.click(0, true);
        assert_eq!(inventory.slots[0], stack(Block::Boards, 2));
        assert_eq!(inventory.cursor, stack(Block::Boards, 3));
        inventory.click(1, true);
        inventory.click(0, true);
        assert_eq!(inventory.slots[1], stack(Block::Boards, 1));
        assert_eq!(inventory.slots[0], stack(Block::Boards, 3));
        assert_eq!(inventory.cursor, stack(Block::Boards, 1));
        inventory.click(0, false);
        assert_eq!(inventory.slots[0], stack(Block::Boards, 4));
        assert_eq!(inventory.cursor, None);
        inventory.click(0, false);
        inventory.click(2, false);
        inventory.click(2, true);
        inventory.click(3, true);
        inventory.click(SLOTS, false);
        assert_eq!(inventory.slots[2], stack(Block::Boards, MAX_STACK));
        assert_eq!(inventory.slots[3], stack(Block::Stone, 2));
        assert_eq!(inventory.cursor, stack(Block::Boards, 3));

        inventory.click(3, false);
        assert_eq!(inventory.slots[3], stack(Block::Boards, 3));
        assert_eq!(inventory.cursor, stack(Block::Stone, 2));
        assert!(inventory.is_valid());
    }

    #[test]
    fn insert_and_quick_move_consolidate_before_using_empty_slots() {
        let mut inventory = empty();
        inventory.slots[BELT + 1] = stack(Block::Stone, MAX_STACK - 2);
        assert_eq!(inventory.insert(Block::Stone, 5), 0);
        assert_eq!(inventory.slots[BELT + 1], stack(Block::Stone, MAX_STACK));
        assert_eq!(inventory.slots[0], stack(Block::Stone, 3));

        inventory.slots[BELT + 2..].fill(stack(Block::Dirt, MAX_STACK));
        inventory.slots[BELT] = stack(Block::Stone, MAX_STACK - 1);
        inventory.cursor = stack(Block::Stone, 7);
        inventory.quick_move(0);
        assert_eq!(inventory.slots[BELT], stack(Block::Stone, MAX_STACK));
        assert_eq!(inventory.slots[0], stack(Block::Stone, 2));
        inventory.quick_move(BELT);
        assert_eq!(inventory.slots[0], stack(Block::Stone, MAX_STACK));
        assert_eq!(inventory.slots[1], stack(Block::Stone, 2));
        assert_eq!(inventory.slots[BELT], None);
        assert_eq!(inventory.cursor, stack(Block::Stone, 7));

        let free_space = MAX_STACK * BELT as u16 - 2;
        assert_eq!(
            inventory.insert(Block::Stone, u16::MAX),
            u16::MAX - free_space
        );
        assert!(inventory.is_valid());
    }

    #[test]
    fn full_inventory_crafting_is_atomic_and_uses_freed_slots() {
        let mut inventory = empty();
        inventory.slots.fill(stack(Block::Dirt, MAX_STACK));
        inventory.slots[0] = stack(Block::Log, 2);
        inventory.slots[1] = stack(Block::Boards, MAX_STACK - 1);
        inventory.selected = 1;
        inventory.cursor = stack(Block::Boards, 2);
        let recipe = recipe_for(Block::Boards);
        let before = inventory.clone();

        assert!(!inventory.can_craft(recipe));
        assert!(!inventory.craft(recipe));
        assert_eq!(inventory.slots, before.slots);
        assert_eq!(inventory.selected, before.selected);
        assert_eq!(inventory.cursor, before.cursor);

        inventory.slots[BELT] = stack(Block::Log, 1);
        assert!(inventory.can_craft(recipe));
        assert!(inventory.craft(recipe));
        assert_eq!(inventory.slots[0], stack(Block::Log, 2));
        assert_eq!(inventory.slots[1], stack(Block::Boards, MAX_STACK));
        assert_eq!(inventory.slots[BELT], stack(Block::Boards, 3));
        assert_eq!(inventory.cursor, before.cursor);
    }

    #[test]
    fn starter_can_craft_a_gate_after_gathering_and_transfer_it_to_the_belt() {
        let mut inventory = Inventory::starter();
        let gate = recipe_for(Block::Gate);
        assert!(inventory.is_valid());
        assert_eq!(inventory.selected(), stack(Block::Boards, 16));
        assert_eq!(inventory.slots[1], stack(Block::Stone, 12));
        assert_eq!(inventory.slots[2], stack(Block::Lamp, 4));
        assert!(
            !inventory
                .slots
                .iter()
                .flatten()
                .any(|stack| stack.block == Block::Gate)
        );

        inventory.cursor = stack(Block::Log, 1);
        assert!(!inventory.can_craft(gate));
        inventory.click(5, false);

        let stone = inventory.slots[1].take();
        let before = inventory.slots;
        assert!(!inventory.craft(gate));
        assert_eq!(inventory.slots, before);
        inventory.slots[1] = stone;

        assert!(inventory.craft(gate));
        assert_eq!(inventory.slots[0], stack(Block::Boards, 12));
        assert_eq!(inventory.slots[1], stack(Block::Stone, 10));
        assert_eq!(inventory.slots[3], stack(Block::Gate, 1));
        inventory.quick_move(3);
        assert_eq!(inventory.slots[BELT], stack(Block::Gate, 1));
        inventory.quick_move(BELT);
        inventory.selected = 3;
        assert_eq!(inventory.consume_selected(), Some(Block::Gate));
        assert_eq!(inventory.consume_selected(), None);
        assert!(inventory.is_valid());
    }

    #[test]
    fn validates_belt_selection_slots_and_cursor() {
        let mut inventory = empty();
        inventory.slots[BELT] = stack(Block::Water, 1);
        inventory.selected = BELT;
        assert!(!inventory.is_valid());
        assert_eq!(inventory.selected(), None);
        assert_eq!(inventory.consume_selected(), None);
        inventory.selected = BELT - 1;

        for invalid in [
            stack(Block::Air, 1),
            stack(Block::Stone, 0),
            stack(Block::Stone, MAX_STACK + 1),
        ] {
            inventory.slots[0] = invalid;
            assert!(!inventory.is_valid());
            inventory.slots[0] = None;
            inventory.cursor = invalid;
            assert!(!inventory.is_valid());
            inventory.cursor = None;
        }
        assert!(inventory.is_valid());
        assert_eq!(inventory.insert(Block::Air, 1), 1);
    }
}
