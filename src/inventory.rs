use crate::world::Block;
use serde::{Deserialize, Serialize};

pub const BELT: usize = 8;
pub const SLOTS: usize = 32;
const MAX_STACK: u16 = 64;
const MAX_INVENTORY_ITEMS: u16 = MAX_STACK * SLOTS as u16;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stack {
    pub block: Block,
    pub count: u16,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Inventory {
    pub slots: [Option<Stack>; SLOTS],
    pub selected: usize,
    pub cursor: Option<Stack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pinned_recipes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpreadMode {
    Evenly,
    OnePerPocket,
}

pub struct Recipe {
    pub id: &'static str,
    pub name: &'static str,
    pub inputs: &'static [(Block, u16)],
    pub output: Stack,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CraftAvailability {
    Ready,
    MissingMaterials,
    NoRoom,
}

pub const RECIPES: &[Recipe] = &[
    Recipe {
        id: "saw-boards",
        name: "Saw boards",
        inputs: &[(Block::Log, 1)],
        output: Stack {
            block: Block::Boards,
            count: 4,
        },
    },
    Recipe {
        id: "cut-slate",
        name: "Cut slate",
        inputs: &[(Block::Stone, 2)],
        output: Stack {
            block: Block::Slate,
            count: 2,
        },
    },
    Recipe {
        id: "fire-bricks",
        name: "Fire bricks",
        inputs: &[(Block::Clay, 2), (Block::Log, 1)],
        output: Stack {
            block: Block::Brick,
            count: 4,
        },
    },
    Recipe {
        id: "make-lamp",
        name: "Make a lamp",
        inputs: &[(Block::Boards, 1), (Block::Ember, 1)],
        output: Stack {
            block: Block::Lamp,
            count: 1,
        },
    },
    Recipe {
        id: "assemble-waypost",
        name: "Assemble a waypost",
        inputs: &[(Block::Log, 1), (Block::Boards, 4), (Block::Stone, 2)],
        output: Stack {
            block: Block::Gate,
            count: 1,
        },
    },
    Recipe {
        id: "build-trestle",
        name: "Build a trestle",
        inputs: &[(Block::Boards, 6), (Block::Stone, 2)],
        output: Stack {
            block: Block::Trestle,
            count: 1,
        },
    },
    Recipe {
        id: "join-cache",
        name: "Join a supply cache",
        inputs: &[(Block::Boards, 5), (Block::Stone, 2)],
        output: Stack {
            block: Block::Cache,
            count: 1,
        },
    },
    Recipe {
        id: "copper-runways",
        name: "Build copper runways",
        inputs: &[(Block::Boards, 2), (Block::Slate, 1)],
        output: Stack {
            block: Block::Runway,
            count: 2,
        },
    },
    Recipe {
        id: "assemble-kiln",
        name: "Assemble a draft kiln",
        inputs: &[(Block::Stone, 4), (Block::Brick, 2), (Block::Lamp, 1)],
        output: Stack {
            block: Block::Kiln,
            count: 1,
        },
    },
    Recipe {
        id: "weave-reed-mat",
        name: "Weave reed mats",
        inputs: &[(Block::Bloom, 2), (Block::Boards, 1)],
        output: Stack {
            block: Block::ReedMat,
            count: 3,
        },
    },
    Recipe {
        id: "dress-rift-paver",
        name: "Dress rift pavers",
        inputs: &[(Block::Basalt, 2), (Block::Slate, 1)],
        output: Stack {
            block: Block::RiftPaver,
            count: 3,
        },
    },
    Recipe {
        id: "compose-chalk-mosaic",
        name: "Lay chalk mosaics",
        inputs: &[(Block::Chalk, 2), (Block::Glaze, 1)],
        output: Stack {
            block: Block::ChalkMosaic,
            count: 3,
        },
    },
    Recipe {
        id: "press-marbled-brick",
        name: "Press marbled bricks",
        inputs: &[(Block::Brick, 2), (Block::Chalk, 1), (Block::Clay, 1)],
        output: Stack {
            block: Block::MarbledBrick,
            count: 4,
        },
    },
    Recipe {
        id: "stamp-copper-facet",
        name: "Stamp copper facets",
        inputs: &[(Block::Runway, 1), (Block::CinderBrick, 1)],
        output: Stack {
            block: Block::CopperFacet,
            count: 2,
        },
    },
];

impl Inventory {
    pub fn starter() -> Self {
        let mut inventory = Self::default();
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

    /// Distribute held items across the compatible pockets in the order visited.
    pub fn spread(&mut self, visited: impl IntoIterator<Item = usize>, mode: SpreadMode) {
        spread_stack(&mut self.slots, &mut self.cursor, visited, mode);
    }

    /// Move to the opposite section, keeping any remainder in its source slot.
    pub fn quick_move(&mut self, slot: usize) -> StockTransfer {
        let (belt, pack) = self.slots.split_at_mut(BELT);
        let (section, destination, index) = if slot < BELT {
            (belt, pack, slot)
        } else {
            (pack, belt, slot - BELT)
        };
        section
            .get_mut(index)
            .map_or(StockTransfer::Empty, |source| {
                move_stack(source, destination)
            })
    }

    pub fn swap_with_belt(&mut self, slot: usize, belt_slot: usize) {
        if slot < SLOTS && belt_slot < BELT {
            self.slots.swap(slot, belt_slot);
        }
    }

    /// Gather matching materials in pocket order without disturbing other stacks.
    pub fn collect_held(&mut self) {
        gather_stack(&mut self.cursor, &mut self.slots);
    }

    /// Craft one batch using the inventory slots for both ingredients and output.
    pub fn craft(&mut self, recipe: &Recipe) -> bool {
        self.craft_quantity(recipe, 1).is_some()
    }

    /// Commit the whole request once both its ingredients and its output fit.
    pub fn craft_quantity(&mut self, recipe: &Recipe, batches: u16) -> Option<u16> {
        let (slots, output) = self.crafted_slots(recipe, batches)?;
        self.slots = slots;
        Some(output)
    }

    pub fn craft_maximum(&mut self, recipe: &Recipe) -> Option<u16> {
        self.craft_quantity(recipe, self.maximum_batches(recipe)?)
    }

    /// Count capacity at each stack boundary before doing a single inventory write.
    pub fn maximum_batches(&self, recipe: &Recipe) -> Option<u16> {
        let output = recipe.output.block;
        if matches!(output, Block::Air | Block::Anchor) {
            return None;
        }
        let per_batch = recipe.output.count;
        let mut upper = MAX_INVENTORY_ITEMS.checked_div(per_batch)?;
        let mut costs = [0_u16; Block::ALL.len()];
        for &(block, needed) in recipe.inputs {
            if matches!(block, Block::Air | Block::Anchor) || needed == 0 {
                return None;
            }
            let cost = &mut costs[block as usize];
            *cost = cost.checked_add(needed)?;
        }
        let base_room: u16 = self
            .slots
            .iter()
            .map(|slot| match slot {
                None => MAX_STACK,
                Some(stack) if stack.block == output => MAX_STACK.saturating_sub(stack.count),
                Some(_) => 0,
            })
            .sum();
        let mut released_at = [0; SLOTS];
        let mut released_count = 0;
        for (block, needed) in Block::ALL
            .into_iter()
            .zip(costs)
            .filter(|(_, cost)| *cost != 0)
        {
            let mut stacks = [0; SLOTS];
            let mut count = 0;
            for stack in self
                .slots
                .iter()
                .flatten()
                .filter(|slot| slot.block == block)
            {
                stacks[count] = stack.count;
                count += 1;
            }
            let amounts = &mut stacks[..count];
            let available: u16 = amounts.iter().sum();
            upper = upper.min(available / needed);
            if block == output {
                continue;
            }
            amounts.sort_unstable();
            let mut spent = 0;
            for &amount in amounts.iter() {
                spent += amount;
                released_at[released_count] = spent.div_ceil(needed);
                released_count += 1;
            }
        }
        let released_at = &mut released_at[..released_count];
        released_at.sort_unstable();
        while upper > 0 {
            let cleared = released_at.partition_point(|&batches| batches <= upper) as u16;
            let room = base_room + cleared * MAX_STACK + costs[output as usize] * upper;
            let room_limit = room / per_batch;
            if room_limit >= upper {
                return Some(upper);
            }
            // Fewer batches never release more room, so the gap cannot contain a fit.
            upper = room_limit;
        }
        None
    }

    pub fn craft_availability(&self, recipe: &Recipe) -> CraftAvailability {
        let Some(mut slots) = self.spent_slots(recipe.inputs, 1) else {
            return CraftAvailability::MissingMaterials;
        };
        if recipe.output.count > 0
            && insert_into(&mut slots, recipe.output.block, recipe.output.count) == 0
        {
            CraftAvailability::Ready
        } else {
            CraftAvailability::NoRoom
        }
    }

    pub fn owned(&self, block: Block) -> u16 {
        self.slots
            .iter()
            .flatten()
            .filter(|slot| slot.block == block)
            .map(|slot| slot.count)
            .sum()
    }

    pub fn can_pay(&self, cost: &[(Block, u16)]) -> bool {
        self.spent_slots(cost, 1).is_some()
    }

    pub fn pay(&mut self, cost: &[(Block, u16)]) -> bool {
        let Some(slots) = self.spent_slots(cost, 1) else {
            return false;
        };
        self.slots = slots;
        true
    }

    pub fn pinned(&self, recipe: &Recipe) -> bool {
        self.pinned_recipes.iter().any(|id| id == recipe.id)
    }

    pub fn toggle_pin(&mut self, recipe: &Recipe) {
        if let Some(index) = self.pinned_recipes.iter().position(|id| id == recipe.id) {
            self.pinned_recipes.remove(index);
        } else if RECIPES.iter().any(|entry| entry.id == recipe.id) {
            self.pinned_recipes.push(recipe.id.into());
        }
    }

    pub fn is_valid(&self) -> bool {
        self.selected < BELT
            && self.pinned_recipes.iter().enumerate().all(|(index, id)| {
                RECIPES.iter().any(|recipe| recipe.id == id)
                    && !self.pinned_recipes[..index].contains(id)
            })
            && self
                .slots
                .iter()
                .chain(std::iter::once(&self.cursor))
                .flatten()
                .copied()
                .all(valid_stack)
    }

    fn crafted_slots(
        &self,
        recipe: &Recipe,
        batches: u16,
    ) -> Option<([Option<Stack>; SLOTS], u16)> {
        let block = recipe.output.block;
        let count = recipe.output.count.checked_mul(batches)?;
        if count == 0 || count > MAX_INVENTORY_ITEMS {
            return None;
        }
        let mut slots = self.spent_slots(recipe.inputs, batches)?;
        (insert_into(&mut slots, block, count) == 0).then_some((slots, count))
    }

    fn spent_slots(&self, cost: &[(Block, u16)], batches: u16) -> Option<[Option<Stack>; SLOTS]> {
        let mut slots = self.slots;
        for &(block, per_batch) in cost {
            let mut count = per_batch.checked_mul(batches)?;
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

pub(crate) fn can_spread_into(held: Stack, target: Option<Stack>) -> bool {
    target.is_none_or(|stack| stack.block == held.block && stack.count < MAX_STACK)
}

pub(crate) fn spread_stack<const N: usize>(
    slots: &mut [Option<Stack>; N],
    cursor: &mut Option<Stack>,
    visited: impl IntoIterator<Item = usize>,
    mode: SpreadMode,
) {
    let Some(held) = cursor.filter(|&stack| valid_stack(stack)) else {
        return;
    };
    let mut targets = [0; N];
    let mut used = [false; N];
    let mut count = 0;
    for index in visited {
        if let Some(target) = slots.get(index)
            && !used[index]
            && can_spread_into(held, *target)
        {
            targets[count] = index;
            used[index] = true;
            count += 1;
        }
    }
    let rounds = match mode {
        SpreadMode::Evenly => held.count,
        SpreadMode::OnePerPocket => 1,
    };
    let mut remaining = held.count;
    for _ in 0..rounds {
        let at_start = remaining;
        for &index in &targets[..count] {
            let quantity = slots[index].map_or(0, |stack| stack.count);
            if quantity < MAX_STACK {
                slots[index] = stack_with_count(held.block, quantity + 1);
                remaining -= 1;
                if remaining == 0 {
                    break;
                }
            }
        }
        if remaining == 0 || remaining == at_start {
            break;
        }
    }
    *cursor = stack_with_count(held.block, remaining);
}

pub(crate) fn gather_stack(cursor: &mut Option<Stack>, slots: &mut [Option<Stack>]) {
    let Some(held) = cursor.filter(|&stack| valid_stack(stack)) else {
        return;
    };
    for slot in slots {
        if cursor.is_some_and(|stack| stack.count == MAX_STACK) {
            break;
        }
        if slot.is_some_and(|stack| stack.block == held.block) {
            move_stack(slot, std::slice::from_mut(cursor));
        }
    }
}

pub(crate) fn valid_stack(stack: Stack) -> bool {
    !matches!(stack.block, Block::Air | Block::Anchor) && (1..=MAX_STACK).contains(&stack.count)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StockTransfer {
    Empty,
    Rejected(&'static str),
    NoRoom,
    Moved { count: u16, remaining: u16 },
}

pub(crate) fn move_stack(
    source: &mut Option<Stack>,
    destination: &mut [Option<Stack>],
) -> StockTransfer {
    let Some(stack) = *source else {
        return StockTransfer::Empty;
    };
    let remaining = insert_into(destination, stack.block, stack.count);
    if remaining == stack.count {
        return StockTransfer::NoRoom;
    }
    *source = stack_with_count(stack.block, remaining);
    StockTransfer::Moved {
        count: stack.count - remaining,
        remaining,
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
        Inventory::default()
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
    fn craftable_finishes_preserve_stable_recipe_pins_through_reload() {
        let mut inventory = empty();
        for finish in [
            Block::ReedMat,
            Block::RiftPaver,
            Block::ChalkMosaic,
            Block::MarbledBrick,
            Block::CopperFacet,
        ] {
            let recipe = recipe_for(finish);
            for &(block, count) in recipe.inputs {
                assert_eq!(inventory.insert(block, count), 0);
            }
            assert!(inventory.craft(recipe));
            assert_eq!(inventory.owned(finish), recipe.output.count);
            inventory.toggle_pin(recipe);
        }
        let data = serde_json::to_value(&inventory).unwrap();
        let mut reopened: Inventory = serde_json::from_value(data.clone()).unwrap();
        assert!(reopened.is_valid());
        let mosaic = recipe_for(Block::ChalkMosaic);
        assert!(reopened.pinned(mosaic));
        reopened.toggle_pin(mosaic);
        assert!(!reopened.pinned(mosaic));
        let mut legacy = data;
        legacy.as_object_mut().unwrap().remove("pinned_recipes");
        let legacy: Inventory = serde_json::from_value(legacy).unwrap();
        assert!(legacy.is_valid());
        assert!(!legacy.pinned(mosaic));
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
    fn drag_spread_respects_capacity_order_and_incompatible_slots() {
        let mut inventory = empty();
        inventory.cursor = stack(Block::Stone, 8);
        inventory.slots[2] = stack(Block::Stone, MAX_STACK - 1);
        inventory.slots[5] = stack(Block::Log, 5);
        let drag = [7, 2, 7, 1, 5, usize::MAX];
        inventory.spread(drag, SpreadMode::Evenly);
        assert_eq!(inventory.slots[7], stack(Block::Stone, 4));
        assert_eq!(inventory.slots[2], stack(Block::Stone, MAX_STACK));
        assert_eq!(inventory.slots[1], stack(Block::Stone, 3));
        assert_eq!(inventory.slots[5], stack(Block::Log, 5));
        assert_eq!(inventory.cursor, None);

        inventory.cursor = stack(Block::Stone, 8);
        inventory.spread(drag, SpreadMode::OnePerPocket);
        assert_eq!(inventory.slots[7], stack(Block::Stone, 5));
        assert_eq!(inventory.slots[2], stack(Block::Stone, MAX_STACK));
        assert_eq!(inventory.slots[1], stack(Block::Stone, 4));
        assert_eq!(inventory.cursor, stack(Block::Stone, 6));
    }

    #[test]
    fn belt_swaps_and_matching_collection_preserve_selection_and_overflow() {
        let mut inventory = empty();
        inventory.selected = 3;
        inventory.cursor = stack(Block::Boards, 8);
        inventory.slots[3] = stack(Block::Stone, 12);
        inventory.slots[BELT] = stack(Block::Boards, 26);
        inventory.slots[BELT + 2] = stack(Block::Boards, 44);
        inventory.swap_with_belt(BELT, 3);
        inventory.swap_with_belt(SLOTS, 3);
        inventory.swap_with_belt(BELT, BELT);
        assert_eq!(inventory.selected(), stack(Block::Boards, 26));
        assert_eq!(inventory.slots[BELT], stack(Block::Stone, 12));

        inventory.collect_held();
        assert_eq!(inventory.cursor, stack(Block::Boards, MAX_STACK));
        assert_eq!(inventory.selected(), None);
        assert_eq!(inventory.slots[BELT + 2], stack(Block::Boards, 14));
        assert_eq!(inventory.slots[BELT], stack(Block::Stone, 12));
    }

    #[test]
    fn largest_batch_can_free_a_slot_in_a_full_pack() {
        let recipe = recipe_for(Block::Boards);
        let mut inventory = empty();
        inventory.slots.fill(stack(Block::Dirt, MAX_STACK));
        inventory.slots[2] = stack(Block::Log, 2);
        inventory.cursor = stack(Block::Log, 1);

        assert!(!inventory.craft(recipe));
        assert_eq!(inventory.craft_maximum(recipe), Some(8));
        assert_eq!(inventory.slots[2], stack(Block::Boards, 8));
        assert_eq!(inventory.cursor, stack(Block::Log, 1));
    }

    #[test]
    fn batch_capacity_matches_atomic_spending_when_stacks_clear_at_different_sizes() {
        let cases = [
            Recipe {
                id: "mixed",
                name: "mixed",
                inputs: &[(Block::Log, 3), (Block::Stone, 1)],
                output: Stack {
                    block: Block::Boards,
                    count: 4,
                },
            },
            Recipe {
                id: "reuse",
                name: "reuse",
                inputs: &[(Block::Log, 1), (Block::Log, 1), (Block::Boards, 1)],
                output: Stack {
                    block: Block::Boards,
                    count: 2,
                },
            },
        ];
        for pattern in 0..21 {
            let mut inventory = empty();
            for (index, pocket) in inventory.slots.iter_mut().enumerate() {
                let count = (index as u16 * 21 + pattern * 11) % MAX_STACK + 1;
                *pocket = match (index as u16 + pattern) % 8 {
                    0..=2 => stack(Block::Log, count),
                    3..=4 => stack(Block::Stone, count),
                    5 if pattern % 3 == 0 => None,
                    5..=6 => stack(Block::Boards, count),
                    _ => stack(Block::Dirt, count),
                };
            }
            for recipe in &cases {
                let brute_force = (1..=MAX_INVENTORY_ITEMS / recipe.output.count)
                    .rev()
                    .find(|&count| inventory.crafted_slots(recipe, count).is_some());
                assert_eq!(
                    inventory.maximum_batches(recipe),
                    brute_force,
                    "pattern {pattern} {}",
                    recipe.id
                );
            }
        }
    }

    #[test]
    fn requested_crafting_is_atomic_and_repeated_inputs_share_supply() {
        let recipe = Recipe {
            id: "test",
            name: "test",
            inputs: &[(Block::Stone, 1), (Block::Stone, 2)],
            output: Stack {
                block: Block::Slate,
                count: 4,
            },
        };
        let mut inventory = empty();
        inventory.slots[0] = stack(Block::Stone, 8);
        let before = inventory.slots;
        assert!(inventory.craft_quantity(&recipe, 0).is_none());
        assert!(inventory.craft_quantity(&recipe, 3).is_none());
        assert!(inventory.craft_quantity(&recipe, u16::MAX).is_none());
        assert_eq!(inventory.slots, before);
        assert_eq!(inventory.craft_maximum(&recipe), Some(8));
        assert_eq!(inventory.slots[0], stack(Block::Stone, 2));
        assert_eq!(inventory.slots[1], stack(Block::Slate, 8));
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

        assert_eq!(
            inventory.craft_availability(recipe),
            CraftAvailability::NoRoom
        );
        assert!(!inventory.craft(recipe));
        assert_eq!(inventory.slots, before.slots);
        assert_eq!(inventory.selected, before.selected);
        assert_eq!(inventory.cursor, before.cursor);

        inventory.slots[BELT] = stack(Block::Log, 1);
        assert_eq!(
            inventory.craft_availability(recipe),
            CraftAvailability::Ready
        );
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
        assert_eq!(inventory.owned(Block::Log), 0);
        assert_eq!(
            inventory.craft_availability(gate),
            CraftAvailability::MissingMaterials
        );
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
