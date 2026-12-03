use crate::inventory::{
    BELT, Inventory, SLOTS, SpreadMode, Stack, StockTransfer, click_stack, gather_stack,
    insert_into, move_stack, spread_stack, valid_stack,
};
use crate::storage::Cache;
use crate::world::{Block, Pos, Realm};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineKind {
    Runway,
    Kiln,
}

impl MachineKind {
    pub fn from_block(block: Block) -> Option<Self> {
        match block {
            Block::Runway => Some(Self::Runway),
            Block::Kiln => Some(Self::Kiln),
            _ => None,
        }
    }

    pub fn block(self) -> Block {
        match self {
            Self::Runway => Block::Runway,
            Self::Kiln => Block::Kiln,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Facing {
    North,
    East,
    South,
    West,
}

impl Facing {
    pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    pub fn name(self) -> &'static str {
        match self {
            Self::North => "North",
            Self::East => "East",
            Self::South => "South",
            Self::West => "West",
        }
    }

    pub fn offset(self) -> Pos {
        match self {
            Self::North => [0, 0, 1],
            Self::East => [-1, 0, 0],
            Self::South => [0, 0, -1],
            Self::West => [1, 0, 0],
        }
    }

    fn neighbor(self, [x, y, z]: Pos, sign: i32) -> Option<Pos> {
        let [dx, _, dz] = self.offset();
        Some([x.checked_add(sign * dx)?, y, z.checked_add(sign * dz)?])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Feed,
    Fuel,
    Output,
}

impl Slot {
    const ALL: [Self; 3] = [Self::Feed, Self::Fuel, Self::Output];

    pub fn pocket(self) -> usize {
        SLOTS + self as usize
    }

    pub fn from_pocket(pocket: usize) -> Option<Self> {
        Self::ALL.get(pocket.checked_sub(SLOTS)?).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunwaySupply {
    Disconnected,
    Waiting,
    Available,
    Rejected { stack: Stack, filter: Block },
}

#[derive(Debug, Clone, Copy)]
pub struct Firing {
    pub input: Block,
    pub output: Stack,
    pub ticks: u8,
}

pub const FIRINGS: &[Firing] = &[
    Firing {
        input: Block::Clay,
        output: Stack {
            block: Block::Brick,
            count: 2,
        },
        ticks: 8,
    },
    Firing {
        input: Block::Sand,
        output: Stack {
            block: Block::Glaze,
            count: 2,
        },
        ticks: 10,
    },
    Firing {
        input: Block::Basalt,
        output: Stack {
            block: Block::CinderBrick,
            count: 2,
        },
        ticks: 12,
    },
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub kind: MachineKind,
    pub facing: Facing,
    pub filter: Option<Block>,
    feed: Option<Stack>,
    fuel: Option<Stack>,
    output: Option<Stack>,
    elapsed: u8,
    #[serde(skip)]
    sent: Option<CargoSend>,
    #[serde(skip)]
    received: Option<CargoReceipt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CargoSend {
    pub block: Block,
    pub facing: Facing,
    pub to_runway: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CargoReceipt {
    block: Block,
    cache_facing: Option<Facing>,
}

impl Machine {
    pub fn new(kind: MachineKind, facing: Facing) -> Self {
        Self {
            kind,
            facing,
            filter: None,
            feed: None,
            fuel: None,
            output: None,
            elapsed: 0,
            sent: None,
            received: None,
        }
    }

    /// Whether every buffer is empty, including the output awaiting collection.
    pub fn empty(&self) -> bool {
        self.feed.is_none() && self.fuel.is_none() && self.output.is_none()
    }

    /// Validate saved workshop state, including paused firings.
    pub fn valid(&self) -> bool {
        if ![self.feed, self.fuel, self.output]
            .into_iter()
            .flatten()
            .all(valid_stack)
        {
            return false;
        }
        match self.kind {
            MachineKind::Runway => {
                self.feed.is_none()
                    && self.fuel.is_none()
                    && self.elapsed == 0
                    && self.filter.is_none_or(|block| valid_stack(single(block)))
            }
            MachineKind::Kiln => {
                let firing = self.firing();
                self.filter.is_none()
                    && self.feed.is_none_or(|_| firing.is_some())
                    && self.fuel.is_none_or(|stack| is_fuel(stack.block))
                    && self.output.is_none_or(|stack| {
                        FIRINGS
                            .iter()
                            .any(|firing| firing.output.block == stack.block)
                    })
                    && (self.elapsed == 0 || firing.is_some_and(|f| self.elapsed < f.ticks))
            }
        }
    }

    pub fn stack(&self, slot: Slot) -> Option<Stack> {
        match slot {
            Slot::Feed => self.feed,
            Slot::Fuel => self.fuel,
            Slot::Output => self.output,
        }
    }

    /// A runway has payload or a kiln has everything needed to advance.
    pub fn active(&self) -> bool {
        match self.kind {
            MachineKind::Runway => self.output.is_some(),
            MachineKind::Kiln => self.ready_firing().is_some(),
        }
    }

    /// Whether this machine sent or received an item during the latest pulse.
    pub fn throughput(&self) -> bool {
        self.sent.is_some() || self.received.is_some()
    }

    pub(crate) fn sent_cargo(&self) -> Option<CargoSend> {
        self.sent
    }

    pub(crate) fn pulled_cargo(&self) -> Option<(Block, Facing)> {
        let receipt = self.received?;
        Some((receipt.block, receipt.cache_facing?))
    }

    /// Runway stock already at rest. The latest arrival is drawn along its route.
    pub(crate) fn queued_cargo(&self) -> Option<Block> {
        let stack = self.output?;
        let arriving = self
            .received
            .is_some_and(|receipt| receipt.block == stack.block);
        (stack.count > u16::from(arriving)).then_some(stack.block)
    }

    pub fn progress(&self) -> f32 {
        self.firing().map_or(0.0, |firing| {
            f32::from(self.elapsed) / f32::from(firing.ticks)
        })
    }

    pub fn click(&mut self, slot: Slot, kit: &mut Inventory, split: bool) {
        if self.kind == MachineKind::Runway && slot != Slot::Output {
            return;
        }
        if let Some(held) = kit.cursor
            && (!valid_stack(held) || !self.accepts(slot, held.block))
        {
            return;
        }
        let input = self.feed.map(|stack| stack.block);
        click_stack(self.slot_mut(slot), &mut kit.cursor, split);
        self.reset_if_feed_changed(input);
    }

    pub fn store_from_kit(&mut self, index: usize, kit: &mut Inventory) -> StockTransfer {
        let Some(source) = kit.slots.get_mut(index) else {
            return StockTransfer::Empty;
        };
        let Some(stack) = *source else {
            return StockTransfer::Empty;
        };
        let slot = match self.kind {
            MachineKind::Runway => Slot::Output,
            MachineKind::Kiln if is_fuel(stack.block) => Slot::Fuel,
            MachineKind::Kiln => Slot::Feed,
        };
        if let Some(reason) = self.deposit_rejection(slot, stack.block) {
            return StockTransfer::Rejected(reason);
        }
        move_stack(source, std::slice::from_mut(self.slot_mut(slot)))
    }

    pub fn take_to_kit(&mut self, slot: Slot, kit: &mut Inventory) -> StockTransfer {
        let input = self.feed.map(|stack| stack.block);
        let result = move_stack(self.slot_mut(slot), &mut kit.slots);
        self.reset_if_feed_changed(input);
        result
    }

    pub(crate) fn deposit_rejection(&self, slot: Slot, block: Block) -> Option<&'static str> {
        if self.accepts(slot, block) {
            return None;
        }
        Some(match (self.kind, slot) {
            (MachineKind::Runway, _) => "Cargo must match the runway filter",
            (MachineKind::Kiln, Slot::Feed) => "Feed requires a material with a firing recipe",
            (MachineKind::Kiln, Slot::Fuel) => "Fuel accepts Log, Boards or Ember",
            (MachineKind::Kiln, Slot::Output) => "Output only allows withdrawals",
        })
    }

    pub fn spread(
        &mut self,
        kit: &mut Inventory,
        visited: impl IntoIterator<Item = usize>,
        mode: SpreadMode,
    ) {
        let Some(held) = kit.cursor else { return };
        let mut pockets = [None; SLOTS + Slot::ALL.len()];
        pockets[..SLOTS].copy_from_slice(&kit.slots);
        pockets[SLOTS..].copy_from_slice(&Slot::ALL.map(|slot| self.stack(slot)));
        let targets = visited.into_iter().filter(|&pocket| {
            pocket < SLOTS
                || Slot::from_pocket(pocket).is_some_and(|slot| self.accepts(slot, held.block))
        });
        spread_stack(&mut pockets, &mut kit.cursor, targets, mode);
        kit.slots.copy_from_slice(&pockets[..SLOTS]);
        self.store_pockets(&pockets[SLOTS..]);
    }

    pub fn collect_held(&mut self, kit: &mut Inventory, from_machine: bool) {
        let mut contents = Slot::ALL.map(|slot| self.stack(slot));
        let sections = if from_machine {
            [&mut contents[..], &mut kit.slots[..]]
        } else {
            [&mut kit.slots[..], &mut contents[..]]
        };
        for slots in sections {
            gather_stack(&mut kit.cursor, slots);
        }
        self.store_pockets(&contents);
    }

    /// Withdraw into an empty belt slot or exchange only if the input accepts its replacement.
    pub fn swap_with_belt(&mut self, kit: &mut Inventory, slot: Slot, belt: usize) -> bool {
        let Some(source) = kit.slots[..BELT].get_mut(belt) else {
            return false;
        };
        if (self.kind == MachineKind::Runway && slot != Slot::Output)
            || source.is_some_and(|stack| !valid_stack(stack) || !self.accepts(slot, stack.block))
        {
            return false;
        }
        let input = self.feed.map(|stack| stack.block);
        std::mem::swap(self.slot_mut(slot), source);
        self.reset_if_feed_changed(input);
        true
    }

    fn store_pockets(&mut self, pockets: &[Option<Stack>]) {
        let input = self.feed.map(|stack| stack.block);
        for (slot, &stack) in Slot::ALL.into_iter().zip(pockets) {
            *self.slot_mut(slot) = stack;
        }
        self.reset_if_feed_changed(input);
    }

    fn slot_mut(&mut self, slot: Slot) -> &mut Option<Stack> {
        match slot {
            Slot::Feed => &mut self.feed,
            Slot::Fuel => &mut self.fuel,
            Slot::Output => &mut self.output,
        }
    }

    fn reset_if_feed_changed(&mut self, previous: Option<Block>) {
        if self.feed.map(|stack| stack.block) != previous {
            self.elapsed = 0;
        }
    }

    pub(crate) fn accepts(&self, slot: Slot, block: Block) -> bool {
        match (self.kind, slot) {
            (MachineKind::Runway, Slot::Output) => self.filter.is_none_or(|filter| block == filter),
            (MachineKind::Kiln, Slot::Fuel) => is_fuel(block),
            (MachineKind::Kiln, Slot::Feed) => firing_for(block).is_some(),
            _ => false,
        }
    }

    fn can_receive_from(&self, at: Pos, from: Pos) -> bool {
        self.kind != MachineKind::Runway || self.facing.neighbor(at, 1) != Some(from)
    }

    fn receive(&mut self, at: Pos, from: Pos, block: Block, from_cache: bool) -> bool {
        if !self.can_receive_from(at, from) {
            return false;
        }
        let slot = match self.kind {
            MachineKind::Runway => Slot::Output,
            MachineKind::Kiln if is_fuel(block) => Slot::Fuel,
            MachineKind::Kiln => Slot::Feed,
        };
        if !self.accepts(slot, block) {
            return false;
        }
        let target = self.slot_mut(slot);
        let Some(merged) = merged_stack(*target, single(block)) else {
            return false;
        };
        *target = Some(merged);
        self.received = Some(CargoReceipt {
            block,
            cache_facing: from_cache.then_some(self.facing),
        });
        true
    }

    fn firing(&self) -> Option<&'static Firing> {
        firing_for(self.feed?.block)
    }

    fn ready_firing(&self) -> Option<(&'static Firing, Stack)> {
        let firing = self.firing()?;
        if self.elapsed >= firing.ticks
            || !self
                .fuel
                .is_some_and(|stack| is_fuel(stack.block) && valid_stack(stack))
            || !self.feed.is_some_and(valid_stack)
        {
            return None;
        }
        Some((firing, merged_stack(self.output, firing.output)?))
    }

    fn fire(&mut self) -> bool {
        if self.kind != MachineKind::Kiln {
            return false;
        }
        let Some((firing, output)) = self.ready_firing() else {
            return false;
        };
        if self.elapsed + 1 == firing.ticks {
            remove_one(&mut self.feed);
            remove_one(&mut self.fuel);
            self.output = Some(output);
            self.elapsed = 0;
        } else {
            self.elapsed += 1;
        }
        true
    }
}

fn firing_for(input: Block) -> Option<&'static Firing> {
    FIRINGS.iter().find(|firing| firing.input == input)
}

fn is_fuel(block: Block) -> bool {
    matches!(block, Block::Log | Block::Boards | Block::Ember)
}

fn single(block: Block) -> Stack {
    Stack { block, count: 1 }
}

fn merged_stack(current: Option<Stack>, added: Stack) -> Option<Stack> {
    let mut merged = added;
    if let Some(current) = current {
        if current.block != added.block {
            return None;
        }
        merged.count = current.count.checked_add(added.count)?;
    }
    valid_stack(merged).then_some(merged)
}

fn remove_one(slot: &mut Option<Stack>) {
    let stack = slot.as_mut().expect("transfer or firing has a source item");
    stack.count -= 1;
    if stack.count == 0 {
        *slot = None;
    }
}

/// Inspect the current queues of sources that can feed the runway.
pub fn runway_supply(
    realm: Realm,
    pos: Pos,
    cells: &BTreeMap<Pos, Machine>,
    caches: &HashMap<(Realm, Pos), Cache>,
) -> RunwaySupply {
    let Some(runway) = cells.get(&pos).filter(|m| m.kind == MachineKind::Runway) else {
        return RunwaySupply::Disconnected;
    };

    // Visit machine outputs in pulse order, followed by rear cache slots.
    let machine_outputs = [Facing::East, Facing::South, Facing::North, Facing::West]
        .into_iter()
        .filter_map(|direction| {
            let from = direction.neighbor(pos, 1)?;
            let source = cells.get(&from)?;
            (source.facing.neighbor(from, 1) == Some(pos) && runway.can_receive_from(pos, from))
                .then_some(source.output)
        });
    let cache_slots = runway
        .facing
        .neighbor(pos, -1)
        .and_then(|behind| caches.get(&(realm, behind)))
        .into_iter()
        .flat_map(|cache| cache.slots.iter().copied());

    let mut connected = false;
    let mut rejected = None;
    for candidate in machine_outputs.chain(cache_slots) {
        connected = true;
        if let Some(stack) = candidate.filter(|&stack| valid_stack(stack)) {
            if runway.accepts(Slot::Output, stack.block) {
                return RunwaySupply::Available;
            }
            rejected.get_or_insert(stack);
        }
    }
    if let Some((stack, filter)) = rejected.zip(runway.filter) {
        RunwaySupply::Rejected { stack, filter }
    } else if connected {
        RunwaySupply::Waiting
    } else {
        RunwaySupply::Disconnected
    }
}

/// Advance one 250 ms pulse for the machines in this realm.
///
/// Kilns fire first. Machine sends take precedence over cache pulls, and sources
/// within each pass are considered in position order. Returns whether items or
/// firing progress changed.
pub fn pulse(
    realm: Realm,
    cells: &mut BTreeMap<Pos, Machine>,
    caches: &mut HashMap<(Realm, Pos), Cache>,
) -> bool {
    let mut changed = false;
    for machine in cells.values_mut() {
        machine.sent = None;
        machine.received = None;
        changed |= machine.fire();
    }

    // Freeze the source items before any receive can create a new source.
    let sends: Vec<_> = cells
        .iter()
        .filter_map(|(&pos, machine)| {
            let stack = machine.output.filter(|&stack| valid_stack(stack))?;
            Some((pos, machine.facing.neighbor(pos, 1)?, stack.block))
        })
        .collect();
    let mut received_machines = HashSet::new();
    let mut received_caches = HashSet::new();
    for (from, to, block) in sends {
        let to_runway = if let Some(target) = cells.get_mut(&to) {
            if received_machines.contains(&to) || !target.receive(to, from, block, false) {
                continue;
            }
            received_machines.insert(to);
            target.kind == MachineKind::Runway
        } else if let Some(cache) = caches.get_mut(&(realm, to)) {
            if insert_into(&mut cache.slots, block, 1) != 0 {
                continue;
            }
            received_caches.insert(to);
            false
        } else {
            continue;
        };
        let sender = cells.get_mut(&from).expect("known sender");
        remove_one(&mut sender.output);
        sender.sent = Some(CargoSend {
            block,
            facing: sender.facing,
            to_runway,
        });
        changed = true;
    }

    for (&pos, machine) in cells {
        if received_machines.contains(&pos) {
            continue;
        }
        let Some(behind) = machine.facing.neighbor(pos, -1) else {
            continue;
        };
        if received_caches.contains(&behind) {
            continue;
        }
        let Some(cache) = caches.get_mut(&(realm, behind)) else {
            continue;
        };
        for slot in &mut cache.slots {
            if let Some(stack) = *slot
                && valid_stack(stack)
                && machine.receive(pos, behind, stack.block, true)
            {
                remove_one(slot);
                changed = true;
                break;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const REALM: Realm = Realm::Lowlands;
    const ORIGIN: Pos = [0, 0, 0];

    fn stack(block: Block, count: u16) -> Option<Stack> {
        Some(Stack { block, count })
    }

    fn kit() -> Inventory {
        Inventory::default()
    }

    fn runway(facing: Facing, payload: Option<Stack>) -> Machine {
        let mut machine = Machine::new(MachineKind::Runway, facing);
        machine.output = payload;
        machine
    }

    fn kiln(input: Block, fuel: Block) -> Machine {
        let mut machine = Machine::new(MachineKind::Kiln, Facing::North);
        machine.feed = stack(input, 1);
        machine.fuel = stack(fuel, 1);
        machine
    }

    fn totals(
        cells: &BTreeMap<Pos, Machine>,
        caches: &HashMap<(Realm, Pos), Cache>,
    ) -> HashMap<Block, u32> {
        let mut totals = HashMap::new();
        let buffers = cells
            .values()
            .flat_map(|machine| [machine.feed, machine.fuel, machine.output]);
        let storage = caches.values().flat_map(|cache| cache.slots);
        for stack in buffers.chain(storage).flatten() {
            *totals.entry(stack.block).or_default() += u32::from(stack.count);
        }
        totals
    }

    #[test]
    fn cargo_records_the_last_cache_pull_and_send_for_one_pulse() {
        for facing in Facing::ALL {
            let front = facing.neighbor(ORIGIN, 1).unwrap();
            let rear = facing.neighbor(ORIGIN, -1).unwrap();
            let mut cells = BTreeMap::from([(ORIGIN, runway(facing, None))]);
            let mut source = Cache::default();
            source.slots[0] = stack(Block::Stone, 1);
            let mut caches =
                HashMap::from([((REALM, rear), source), ((REALM, front), Cache::default())]);
            let before = totals(&cells, &caches);

            assert!(pulse(REALM, &mut cells, &mut caches));
            assert!(caches[&(REALM, rear)].is_empty());
            assert_eq!(cells[&ORIGIN].pulled_cargo(), Some((Block::Stone, facing)));
            assert_eq!(cells[&ORIGIN].queued_cargo(), None);
            assert_eq!(cells[&ORIGIN].sent_cargo(), None);

            let saved = serde_json::to_value(&cells[&ORIGIN]).unwrap();
            let stationary = serde_json::to_value(runway(facing, stack(Block::Stone, 1))).unwrap();
            assert_eq!(saved, stationary);
            let restored: Machine = serde_json::from_value(saved).unwrap();
            assert_eq!(restored.pulled_cargo(), None);
            assert_eq!(restored.queued_cargo(), Some(Block::Stone));
            assert!(!restored.throughput());

            assert!(pulse(REALM, &mut cells, &mut caches));
            assert!(cells[&ORIGIN].empty());
            assert_eq!(cells[&ORIGIN].pulled_cargo(), None);
            assert_eq!(
                cells[&ORIGIN].sent_cargo(),
                Some(CargoSend {
                    block: Block::Stone,
                    facing,
                    to_runway: false,
                })
            );
            assert_eq!(caches[&(REALM, front)].slots[0], stack(Block::Stone, 1));
            assert_eq!(totals(&cells, &caches), before);

            let saved = serde_json::to_value(&cells[&ORIGIN]).unwrap();
            assert_eq!(saved, serde_json::to_value(runway(facing, None)).unwrap());
            let restored: Machine = serde_json::from_value(saved).unwrap();
            assert_eq!(restored.sent_cargo(), None);
            assert!(!restored.throughput());

            assert!(!pulse(REALM, &mut cells, &mut caches));
            assert_eq!(cells[&ORIGIN].sent_cargo(), None);
            assert!(!cells[&ORIGIN].throughput());
        }
    }

    #[test]
    fn cargo_distinguishes_a_side_fed_relay_from_blocked_queued_stock() {
        let side = [0, 0, 1];
        let sink = [1, 0, 0];
        let mut cells = BTreeMap::from([
            (ORIGIN, runway(Facing::West, stack(Block::Stone, 1))),
            (side, runway(Facing::South, stack(Block::Brick, 2))),
        ]);
        let mut caches = HashMap::from([((REALM, sink), Cache::default())]);
        let before = totals(&cells, &caches);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(
            cells[&ORIGIN].sent_cargo(),
            Some(CargoSend {
                block: Block::Stone,
                facing: Facing::West,
                to_runway: false,
            })
        );
        assert_eq!(cells[&ORIGIN].stack(Slot::Output), stack(Block::Brick, 1));
        assert_eq!(cells[&ORIGIN].queued_cargo(), None);
        assert_eq!(cells[&ORIGIN].pulled_cargo(), None);
        assert_eq!(
            cells[&side].sent_cargo(),
            Some(CargoSend {
                block: Block::Brick,
                facing: Facing::South,
                to_runway: true,
            })
        );
        assert_eq!(cells[&side].queued_cargo(), Some(Block::Brick));
        assert_eq!(totals(&cells, &caches), before);

        caches
            .get_mut(&(REALM, sink))
            .unwrap()
            .slots
            .fill(stack(Block::Stone, 64));
        let before = totals(&cells, &caches);
        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].sent_cargo(), None);
        assert_eq!(cells[&ORIGIN].queued_cargo(), Some(Block::Brick));
        assert_eq!(cells[&ORIGIN].stack(Slot::Output), stack(Block::Brick, 2));
        assert!(cells[&ORIGIN].throughput());
        assert!(cells[&side].empty());
        assert_eq!(cells[&side].sent_cargo().unwrap().block, Block::Brick);
        assert_eq!(totals(&cells, &caches), before);

        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert!(!cells[&ORIGIN].throughput());
        assert_eq!(cells[&ORIGIN].queued_cargo(), Some(Block::Brick));
        assert_eq!(cells[&side].sent_cargo(), None);
    }

    #[test]
    fn transport_conserves_items_and_moves_one_hop_in_either_position_order() {
        for (facing, step) in [(Facing::North, 1), (Facing::South, -1)] {
            let source = [0, 0, -step];
            let second = [0, 0, step];
            let destination = [0, 0, 2 * step];
            let mut cells = BTreeMap::from([
                (ORIGIN, runway(facing, None)),
                (second, runway(facing, None)),
            ]);
            let mut cache = Cache::default();
            cache.slots[0] = stack(Block::Stone, 3);
            let mut caches = HashMap::from([
                ((REALM, source), cache),
                ((REALM, destination), Cache::default()),
            ]);
            let before = totals(&cells, &caches);

            assert!(pulse(REALM, &mut cells, &mut caches));
            assert_eq!(cells[&ORIGIN].output, stack(Block::Stone, 1));
            assert_eq!(cells[&second].output, None);
            assert!(caches[&(REALM, destination)].is_empty());

            assert!(pulse(REALM, &mut cells, &mut caches));
            assert_eq!(cells[&ORIGIN].output, stack(Block::Stone, 1));
            assert_eq!(cells[&second].output, stack(Block::Stone, 1));
            assert!(caches[&(REALM, destination)].is_empty());

            for expected in [1, 2, 3] {
                assert!(pulse(REALM, &mut cells, &mut caches));
                assert_eq!(
                    caches[&(REALM, destination)].slots[0],
                    stack(Block::Stone, expected)
                );
                assert_eq!(totals(&cells, &caches), before);
            }
            assert!(!pulse(REALM, &mut cells, &mut caches));
        }
    }

    #[test]
    fn right_angle_route_conserves_items_and_marks_only_actual_throughput() {
        let rear = [0, 0, -1];
        let bend = [0, 0, 1];
        let sink = [-1, 0, 1];
        let side = [0, 0, 2];
        let mut source = Cache::default();
        source.slots[0] = stack(Block::Stone, 1);
        let mut side_cache = Cache::default();
        side_cache.slots[0] = stack(Block::Dirt, 1);
        let mut cells = BTreeMap::from([
            (ORIGIN, runway(Facing::North, None)),
            (bend, runway(Facing::East, None)),
        ]);
        let mut caches = HashMap::from([
            ((REALM, rear), source),
            ((REALM, sink), Cache::default()),
            ((REALM, side), side_cache),
        ]);
        let before = totals(&cells, &caches);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].output, stack(Block::Stone, 1));
        assert!(cells[&ORIGIN].throughput());
        assert!(cells[&bend].empty());
        assert!(!cells[&bend].throughput());
        assert_eq!(totals(&cells, &caches), before);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&ORIGIN].empty());
        assert!(cells[&ORIGIN].throughput());
        assert_eq!(cells[&bend].output, stack(Block::Stone, 1));
        assert!(cells[&bend].throughput());
        assert!(caches[&(REALM, sink)].is_empty());
        assert_eq!(totals(&cells, &caches), before);

        let saved = serde_json::to_value(&cells[&bend]).unwrap();
        assert!(saved.get("throughput").is_none());
        let restored: Machine = serde_json::from_value(saved).unwrap();
        assert!(!restored.throughput());
        assert_eq!(restored.output, cells[&bend].output);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(!cells[&ORIGIN].throughput());
        assert!(cells[&bend].throughput());
        assert_eq!(caches[&(REALM, sink)].slots[0], stack(Block::Stone, 1));
        assert_eq!(totals(&cells, &caches), before);

        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert!(!cells[&bend].throughput());
        assert_eq!(caches[&(REALM, side)].slots[0], stack(Block::Dirt, 1));
    }

    #[test]
    fn cache_insertion_blocks_extraction_for_the_entire_pulse() {
        let source = [0, 0, -1];
        let target = [0, 0, 1];
        let mut cells = BTreeMap::from([
            (source, runway(Facing::North, stack(Block::Stone, 1))),
            (target, runway(Facing::North, None)),
        ]);
        let mut cache = Cache::default();
        cache.slots[0] = stack(Block::Dirt, 1);
        cache.slots[2] = stack(Block::Stone, 1);
        let mut caches = HashMap::from([((REALM, ORIGIN), cache)]);
        let before = totals(&cells, &caches);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&source].empty());
        assert!(cells[&target].empty());
        assert_eq!(caches[&(REALM, ORIGIN)].slots[1], None);
        assert_eq!(caches[&(REALM, ORIGIN)].slots[2], stack(Block::Stone, 2));

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&target].output, stack(Block::Dirt, 1));
        assert_eq!(totals(&cells, &caches), before);
        assert!(!pulse(REALM, &mut cells, &mut caches));
    }

    #[test]
    fn transfer_honors_runway_direction_filter_and_realm() {
        let rear = [0, 0, -1];
        let front = [0, 0, 1];
        let mut target = runway(Facing::North, None);
        target.filter = Some(Block::Stone);
        let mut cells = BTreeMap::from([
            (rear, runway(Facing::North, stack(Block::Dirt, 1))),
            (front, runway(Facing::South, stack(Block::Stone, 1))),
            (ORIGIN, target),
        ]);
        let mut caches = HashMap::from([((Realm::Skyreach, front), Cache::default())]);
        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&ORIGIN].empty());

        cells.get_mut(&rear).unwrap().output = stack(Block::Stone, 1);
        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].output, stack(Block::Stone, 1));
        assert_eq!(cells[&front].output, stack(Block::Stone, 1));
        assert!(!cells[&front].throughput());
        cells.remove(&front);
        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert!(!cells[&ORIGIN].throughput());
        assert!(caches[&(Realm::Skyreach, front)].is_empty());
    }

    #[test]
    fn runway_supply_reports_the_rejected_kiln_output_until_the_filter_is_cleared() {
        let rear = [0, 0, -1];
        let mut outlet = runway(Facing::North, None);
        outlet.filter = Some(Block::Glaze);
        let mut cells = BTreeMap::from([(ORIGIN, outlet), (rear, kiln(Block::Clay, Block::Log))]);
        let mut caches = HashMap::new();

        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Waiting
        );
        for _ in 0..FIRINGS[0].ticks {
            assert!(pulse(REALM, &mut cells, &mut caches));
        }
        let before = cells.clone();
        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Rejected {
                stack: stack(Block::Brick, 2).unwrap(),
                filter: Block::Glaze,
            }
        );
        assert_eq!(cells, before);
        assert!(cells[&ORIGIN].empty());

        cells.get_mut(&ORIGIN).unwrap().filter = None;
        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Available
        );
        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].output, stack(Block::Brick, 1));
        assert_eq!(cells[&rear].output, stack(Block::Brick, 1));
    }

    #[test]
    fn runway_supply_uses_only_valid_intakes_and_checks_all_connected_sources() {
        let (left, right, rear, front) = ([-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]);
        let mut outlet = runway(Facing::North, None);
        outlet.filter = Some(Block::Glaze);
        let glaze = stack(Block::Glaze, 1);
        let brick = stack(Block::Brick, 2);
        let mut cells = BTreeMap::from([
            (ORIGIN, outlet),
            (left, runway(Facing::North, brick)),
            (front, runway(Facing::South, glaze)),
        ]);
        let mut source = Cache::default();
        source.slots[0] = glaze;
        let mut caches = HashMap::from([
            ((REALM, right), source.clone()),
            ((Realm::Skyreach, rear), source),
        ]);
        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Disconnected
        );

        cells.get_mut(&left).unwrap().facing = Facing::West;
        let mut source = Cache::default();
        source.slots[0] = stack(Block::Dirt, 3);
        caches.insert((REALM, rear), source);
        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Rejected {
                stack: brick.unwrap(),
                filter: Block::Glaze,
            }
        );

        cells.insert(right, runway(Facing::East, glaze));
        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Available
        );
        cells.remove(&right);
        caches.get_mut(&(REALM, rear)).unwrap().slots[3] = glaze;
        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Available
        );

        cells.remove(&left);
        caches.insert((REALM, rear), Cache::default());
        assert_eq!(
            runway_supply(REALM, ORIGIN, &cells, &caches),
            RunwaySupply::Waiting
        );
    }

    #[test]
    fn full_destinations_preserve_sources_until_a_slot_opens() {
        let front = [0, 0, 1];
        let mut cells = BTreeMap::from([(ORIGIN, runway(Facing::North, stack(Block::Stone, 2)))]);
        let mut caches = HashMap::from([(
            (REALM, front),
            Cache {
                slots: [stack(Block::Stone, 64); crate::storage::CACHE_SLOTS],
            },
        )]);
        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].output, stack(Block::Stone, 2));
        caches.get_mut(&(REALM, front)).unwrap().slots[3] = stack(Block::Stone, 63);
        let before = totals(&cells, &caches);
        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].output, stack(Block::Stone, 1));
        assert_eq!(caches[&(REALM, front)].slots[3], stack(Block::Stone, 64));
        assert_eq!(totals(&cells, &caches), before);
        assert!(!pulse(REALM, &mut cells, &mut caches));
    }

    #[test]
    fn position_order_resolves_machine_contention_before_cache_pulls() {
        let left = [-1, 0, 0];
        let right = [1, 0, 0];
        let rear = [0, 0, -1];
        let mut cells = BTreeMap::from([
            (right, runway(Facing::East, stack(Block::Boards, 1))),
            (ORIGIN, Machine::new(MachineKind::Kiln, Facing::North)),
            (left, runway(Facing::West, stack(Block::Clay, 1))),
        ]);
        let mut cache = Cache::default();
        cache.slots[0] = stack(Block::Sand, 1);
        cache.slots[1] = stack(Block::Log, 1);
        cache.slots[2] = stack(Block::Clay, 1);
        let mut caches = HashMap::from([((REALM, rear), cache)]);
        let before = totals(&cells, &caches);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&left].empty());
        assert_eq!(cells[&right].output, stack(Block::Boards, 1));
        assert_eq!(cells[&ORIGIN].feed, stack(Block::Clay, 1));
        assert_eq!(cells[&ORIGIN].fuel, None);
        assert_eq!(caches[&(REALM, rear)].slots[1], stack(Block::Log, 1));

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&right].empty());
        assert_eq!(cells[&ORIGIN].feed, stack(Block::Clay, 1));
        assert_eq!(cells[&ORIGIN].fuel, stack(Block::Boards, 1));
        assert_eq!(cells[&ORIGIN].progress(), 0.0);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&ORIGIN].progress() > 0.0);
        assert_eq!(cells[&ORIGIN].feed, stack(Block::Clay, 2));
        assert_eq!(caches[&(REALM, rear)].slots[0], stack(Block::Sand, 1));
        assert_eq!(caches[&(REALM, rear)].slots[1], stack(Block::Log, 1));
        assert_eq!(caches[&(REALM, rear)].slots[2], None);
        assert_eq!(totals(&cells, &caches), before);
    }

    #[test]
    fn firing_survives_reload_and_consumes_only_at_completion() {
        for (firing, fuel) in FIRINGS
            .iter()
            .zip([Block::Log, Block::Boards, Block::Ember])
        {
            let mut cells = BTreeMap::from([(ORIGIN, kiln(firing.input, fuel))]);
            let mut caches = HashMap::new();
            for elapsed in 1..firing.ticks {
                assert!(pulse(REALM, &mut cells, &mut caches));
                assert_eq!(
                    cells[&ORIGIN].progress(),
                    f32::from(elapsed) / f32::from(firing.ticks)
                );
                assert_eq!(cells[&ORIGIN].feed, stack(firing.input, 1));
                assert_eq!(cells[&ORIGIN].fuel, stack(fuel, 1));
                assert_eq!(cells[&ORIGIN].output, None);
                assert!(!cells[&ORIGIN].throughput());
            }
            let saved = serde_json::to_string(&cells[&ORIGIN]).unwrap();
            let restored: Machine = serde_json::from_str(&saved).unwrap();
            assert!(restored.valid());
            assert_eq!(restored, cells[&ORIGIN]);
            cells.insert(ORIGIN, restored);

            assert!(pulse(REALM, &mut cells, &mut caches));
            assert_eq!(cells[&ORIGIN].feed, None);
            assert_eq!(cells[&ORIGIN].fuel, None);
            assert_eq!(cells[&ORIGIN].output, Some(firing.output));
            assert_eq!(cells[&ORIGIN].progress(), 0.0);
            assert!(!cells[&ORIGIN].active());
            assert!(!pulse(REALM, &mut cells, &mut caches));
        }
    }

    #[test]
    fn finished_firing_sends_one_output_to_a_runway_per_pulse() {
        let runway_pos = [0, 0, 1];
        let cache_pos = [0, 0, 2];
        let mut cells = BTreeMap::from([
            (ORIGIN, kiln(Block::Clay, Block::Ember)),
            (runway_pos, runway(Facing::North, None)),
        ]);
        let mut caches = HashMap::from([((REALM, cache_pos), Cache::default())]);
        for _ in 1..FIRINGS[0].ticks {
            assert!(pulse(REALM, &mut cells, &mut caches));
            assert!(cells[&runway_pos].empty());
        }

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].output, stack(Block::Brick, 1));
        assert!(cells[&ORIGIN].throughput());
        assert_eq!(cells[&runway_pos].output, stack(Block::Brick, 1));
        assert!(caches[&(REALM, cache_pos)].is_empty());

        for expected in [1, 2] {
            assert!(pulse(REALM, &mut cells, &mut caches));
            assert_eq!(
                caches[&(REALM, cache_pos)].slots[0],
                stack(Block::Brick, expected)
            );
        }
        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert!(cells.values().all(Machine::empty));
    }

    #[test]
    fn kiln_waits_for_space_and_resumes_a_partial_firing() {
        let mut machine = kiln(Block::Clay, Block::Log);
        machine.output = stack(Block::Brick, 63);
        let mut cells = BTreeMap::from([(ORIGIN, machine)]);
        let mut caches = HashMap::new();
        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert!(!cells[&ORIGIN].active());
        assert_eq!(cells[&ORIGIN].progress(), 0.0);

        cells.get_mut(&ORIGIN).unwrap().output = stack(Block::Brick, 62);
        for _ in 1..FIRINGS[0].ticks {
            assert!(pulse(REALM, &mut cells, &mut caches));
        }
        let progress = cells[&ORIGIN].progress();
        cells.get_mut(&ORIGIN).unwrap().output = stack(Block::Glaze, 1);
        assert!(!pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&ORIGIN].valid());
        assert!(!cells[&ORIGIN].active());
        assert_eq!(cells[&ORIGIN].progress(), progress);
        assert_eq!(cells[&ORIGIN].feed, stack(Block::Clay, 1));
        assert_eq!(cells[&ORIGIN].fuel, stack(Block::Log, 1));

        let mut kit = kit();
        cells
            .get_mut(&ORIGIN)
            .unwrap()
            .take_to_kit(Slot::Output, &mut kit);
        assert!(pulse(REALM, &mut cells, &mut caches));
        assert_eq!(cells[&ORIGIN].output, stack(Block::Brick, 2));
        assert_eq!(cells[&ORIGIN].fuel, None);
        assert_eq!(kit.slots[0], stack(Block::Glaze, 1));
    }

    #[test]
    fn changing_feed_restarts_processing_and_same_input_keeps_progress() {
        let mut machine = kiln(Block::Clay, Block::Log);
        assert!(machine.fire());
        let progress = machine.progress();
        let mut kit = kit();
        kit.cursor = stack(Block::Clay, 3);
        machine.click(Slot::Feed, &mut kit, true);
        assert_eq!(machine.feed, stack(Block::Clay, 2));
        assert_eq!(machine.progress(), progress);

        kit.cursor = stack(Block::Sand, 1);
        machine.click(Slot::Feed, &mut kit, false);
        assert_eq!(machine.feed, stack(Block::Sand, 1));
        assert_eq!(kit.cursor, stack(Block::Clay, 2));
        assert_eq!(machine.progress(), 0.0);
        for _ in 1..FIRINGS[1].ticks {
            assert!(machine.fire());
            assert_eq!(machine.output, None);
        }
        assert!(machine.fire());
        assert_eq!(machine.output, stack(Block::Glaze, 2));
    }

    #[test]
    fn manual_slots_apply_filters_and_keep_kiln_output_take_only() {
        let mut kit = kit();
        let mut runway = runway(Facing::North, None);
        runway.filter = Some(Block::Stone);
        kit.cursor = stack(Block::Dirt, 3);
        runway.click(Slot::Output, &mut kit, false);
        assert!(runway.empty());
        assert_eq!(kit.cursor, stack(Block::Dirt, 3));
        kit.cursor = stack(Block::Stone, 3);
        runway.click(Slot::Feed, &mut kit, false);
        assert!(runway.empty());
        runway.click(Slot::Output, &mut kit, true);
        assert_eq!(runway.stack(Slot::Output), stack(Block::Stone, 1));
        assert_eq!(kit.cursor, stack(Block::Stone, 2));
        runway.filter = Some(Block::Dirt);
        assert!(runway.valid());
        runway.take_to_kit(Slot::Output, &mut kit);
        assert_eq!(kit.slots[0], stack(Block::Stone, 1));

        let mut kiln = Machine::new(MachineKind::Kiln, Facing::North);
        kit.cursor = stack(Block::Brick, 3);
        kiln.click(Slot::Output, &mut kit, false);
        assert!(kiln.empty());
        kiln.output = stack(Block::Brick, 3);
        kiln.click(Slot::Output, &mut kit, true);
        assert_eq!(kiln.output, stack(Block::Brick, 3));
        assert_eq!(kit.cursor, stack(Block::Brick, 3));
        kit.cursor = None;
        kiln.click(Slot::Output, &mut kit, true);
        assert_eq!(kiln.output, stack(Block::Brick, 1));
        assert_eq!(kit.cursor, stack(Block::Brick, 2));
    }

    #[test]
    fn shared_workshop_gestures_keep_feed_fuel_and_output_rules() {
        let mut machine = kiln(Block::Clay, Block::Log);
        machine.output = stack(Block::Brick, 12);
        assert!(machine.fire());
        let progress = machine.elapsed;
        let mut stock = kit();
        stock.cursor = stack(Block::Log, 5);
        machine.spread(
            &mut stock,
            [
                Slot::Feed.pocket(),
                Slot::Fuel.pocket(),
                Slot::Output.pocket(),
                8,
                9,
            ],
            SpreadMode::Evenly,
        );
        assert_eq!(machine.fuel, stack(Block::Log, 3));
        assert_eq!(stock.slots[8], stack(Block::Log, 2));
        assert_eq!(stock.slots[9], stack(Block::Log, 1));
        assert_eq!(machine.output, stack(Block::Brick, 12));
        assert_eq!(stock.cursor, None);
        assert_eq!(machine.elapsed, progress);

        stock.slots[0] = stack(Block::Sand, 3);
        assert!(!machine.swap_with_belt(&mut stock, Slot::Output, 0));
        assert!(machine.swap_with_belt(&mut stock, Slot::Output, 1));
        assert_eq!(stock.slots[1], stack(Block::Brick, 12));
        assert!(machine.swap_with_belt(&mut stock, Slot::Feed, 0));
        assert_eq!(machine.feed, stack(Block::Sand, 3));
        assert_eq!(machine.elapsed, 0);

        stock.cursor = stack(Block::Sand, 1);
        machine.collect_held(&mut stock, true);
        assert_eq!(machine.feed, None);
        assert_eq!(stock.cursor, stack(Block::Sand, 4));

        let mut runway = runway(Facing::North, stack(Block::Clay, 2));
        runway.filter = Some(Block::Stone);
        stock.cursor = stack(Block::Sand, 4);
        runway.spread(
            &mut stock,
            [Slot::Output.pocket(), 15],
            SpreadMode::OnePerPocket,
        );
        assert_eq!(runway.output, stack(Block::Clay, 2));
        assert_eq!(stock.slots[15], stack(Block::Sand, 1));
        assert_eq!(stock.cursor, stack(Block::Sand, 3));
        assert!(!runway.swap_with_belt(&mut stock, Slot::Feed, 2));
        assert!(runway.swap_with_belt(&mut stock, Slot::Output, 2));
        assert_eq!(stock.slots[2], stack(Block::Clay, 2));
    }

    #[test]
    fn shift_transfer_uses_the_matching_machine_pocket_and_preserves_overflow() {
        let mut machine = Machine::new(MachineKind::Kiln, Facing::North);
        let mut stock = kit();
        machine.feed = stack(Block::Clay, 63);
        stock.slots[2] = stack(Block::Clay, 4);
        stock.slots[3] = stack(Block::Log, 3);
        stock.slots[4] = stack(Block::Chalk, 2);
        assert_eq!(
            machine.store_from_kit(2, &mut stock),
            StockTransfer::Moved {
                count: 1,
                remaining: 3
            },
        );
        assert_eq!(
            machine.store_from_kit(3, &mut stock),
            StockTransfer::Moved {
                count: 3,
                remaining: 0
            },
        );
        assert_eq!(
            machine.store_from_kit(4, &mut stock),
            StockTransfer::Rejected("Feed requires a material with a firing recipe"),
        );
        assert_eq!(machine.feed, stack(Block::Clay, 64));
        assert_eq!(stock.slots[2], stack(Block::Clay, 3));
        assert_eq!(machine.fuel, stack(Block::Log, 3));
        assert_eq!(stock.slots[3], None);
        assert_eq!(stock.slots[4], stack(Block::Chalk, 2));
    }
}
