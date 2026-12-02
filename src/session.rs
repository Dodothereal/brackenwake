use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::thread;

use macroquad::prelude::*;
use serde::{Deserialize, Serialize};

use crate::equipment::{Equipment, ToolKind};
use crate::inventory::Inventory;
use crate::player::{Hit, Player, raycast};
use crate::storage::Cache;
use crate::vitals::Vitals;
use crate::workshop::{self, Facing, Machine, MachineKind, RunwaySupply};
use crate::world::{self, Block, Chunk, Pos, Realm, Region};

pub const DEFAULT_SEED: u64 = 67_309;
const SCHEMA: u32 = 5;
const WORKSHOP_PULSE_TICKS: u8 = 30;

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Edit {
    realm: Realm,
    pos: Pos,
    block: Block,
}

#[derive(Serialize, Deserialize)]
struct StoredCache {
    realm: Realm,
    pos: Pos,
    cache: Cache,
}

#[derive(Serialize, Deserialize)]
struct StoredMachine {
    realm: Realm,
    pos: Pos,
    machine: Machine,
}

#[derive(Serialize, Deserialize)]
struct Save {
    schema: u32,
    generator: u32,
    seed: u64,
    realm: Realm,
    location: [f32; 3],
    yaw: f32,
    pitch: f32,
    flying: bool,
    inventory: Inventory,
    #[serde(default)]
    vitals: Vitals,
    edits: Vec<Edit>,
    #[serde(default)]
    equipment: Equipment,
    #[serde(default)]
    caches: Vec<StoredCache>,
    #[serde(default)]
    workshop: Vec<StoredMachine>,
    #[serde(default)]
    workshop_ticks: [u8; 3],
    #[serde(default)]
    environment_ticks: u64,
    #[serde(default)]
    surveyed_caves: [bool; 3],
}

pub struct Terrain {
    pub seed: u64,
    pub realm: Realm,
    generator: u32,
    cave: Option<world::CaveRoute>,
    pub chunks: HashMap<Region, Arc<Chunk>>,
    edits: HashMap<(Realm, Region), Arc<HashMap<Pos, Block>>>,
}

pub struct MeshArea {
    origin: [i32; 2],
    tiles: [Arc<Chunk>; 9],
    changes: [Option<Arc<HashMap<Pos, Block>>>; 9],
}

fn mesh_neighbors(center: Region) -> [Region; 9] {
    std::array::from_fn(|i| {
        [
            center[0] + (i % 3) as i32 - 1,
            center[1] + (i / 3) as i32 - 1,
        ]
    })
}

impl MeshArea {
    pub fn read_column(&self, x: i32, z: i32) -> [Block; world::HEIGHT] {
        let dx = x.div_euclid(world::SIDE);
        let dz = z.div_euclid(world::SIDE);
        let index = ((dz + 1) * 3 + dx + 1) as usize;
        let mut column =
            *self.tiles[index].column_blocks(x.rem_euclid(world::SIDE), z.rem_euclid(world::SIDE));
        if let Some(changes) = &self.changes[index] {
            for (layer, block) in column.iter_mut().enumerate() {
                let pos = [
                    self.origin[0] + x,
                    world::MIN_Y + layer as i32,
                    self.origin[1] + z,
                ];
                if let Some(&edited) = changes.get(&pos) {
                    *block = edited;
                }
            }
        }
        column
    }

    #[cfg(test)]
    pub fn sample(&self, local: Pos) -> Block {
        let [x, y, z] = local;
        let dx = x.div_euclid(world::SIDE);
        let dz = z.div_euclid(world::SIDE);
        let index = ((dz + 1) * 3 + dx + 1) as usize;
        let global = [self.origin[0] + x, y, self.origin[1] + z];
        if let Some(&block) = self.changes[index]
            .as_ref()
            .and_then(|changes| changes.get(&global))
        {
            return block;
        }
        self.tiles[index].get(x.rem_euclid(world::SIDE), y, z.rem_euclid(world::SIDE))
    }
}

impl Terrain {
    pub fn new(seed: u64, realm: Realm) -> Self {
        Self::with_generator(seed, realm, world::GENERATOR_VERSION)
    }

    fn with_generator(seed: u64, realm: Realm, generator: u32) -> Self {
        Self {
            seed,
            realm,
            generator,
            cave: (generator >= 2).then(|| world::cave_route(seed, realm)),
            chunks: HashMap::new(),
            edits: HashMap::new(),
        }
    }

    pub fn generator_version(&self) -> u32 {
        self.generator
    }

    pub fn cave_route(&self) -> Option<&world::CaveRoute> {
        self.cave.as_ref()
    }

    pub fn prepare(&mut self, region: Region) {
        self.chunks.entry(region).or_insert_with(|| {
            Arc::new(world::generate_versioned(
                self.seed,
                self.realm,
                region,
                self.generator,
            ))
        });
    }

    pub fn prepare_mesh_areas(&mut self, centers: &[Region]) {
        let mut missing = Vec::new();
        for region in centers.iter().copied().flat_map(mesh_neighbors) {
            if !self.chunks.contains_key(&region) && !missing.contains(&region) {
                missing.push(region);
            }
        }
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(4);
        if missing.len() < 5 || workers == 1 {
            for region in missing {
                self.prepare(region);
            }
            return;
        }

        // The arrival neighborhoods overlap. Generate every missing base tile once.
        let (seed, realm, version) = (self.seed, self.realm, self.generator);
        let generate = |bucket: &[Region]| {
            bucket
                .iter()
                .map(|&region| {
                    let chunk = world::generate_versioned(seed, realm, region, version);
                    (region, Arc::new(chunk))
                })
                .collect::<Vec<_>>()
        };
        let mut buckets = missing.chunks(missing.len().div_ceil(workers));
        thread::scope(|scope| {
            let first = buckets.next().expect("missing arrival tiles");
            let jobs: Vec<_> = buckets
                .map(|bucket| scope.spawn(move || generate(bucket)))
                .collect();
            self.chunks.extend(generate(first));
            for job in jobs {
                self.chunks
                    .extend(job.join().expect("arrival tile generation failed"));
            }
        });
    }

    pub fn mesh_area(&mut self, center: Region) -> MeshArea {
        let regions = mesh_neighbors(center);
        let tiles = regions.map(|region| {
            self.prepare(region);
            Arc::clone(&self.chunks[&region])
        });
        let changes = regions.map(|region| self.edits.get(&(self.realm, region)).cloned());
        MeshArea {
            origin: center.map(|value| value * world::SIDE),
            tiles,
            changes,
        }
    }

    fn set(&mut self, pos: Pos, value: Block) {
        let region = world::region_at(pos);
        self.prepare(region);
        let chunk = &self.chunks[&region];
        let base = chunk.get(
            pos[0].rem_euclid(world::SIDE),
            pos[1],
            pos[2].rem_euclid(world::SIDE),
        );
        let records = Arc::make_mut(self.edits.entry((self.realm, region)).or_default());
        if value == base {
            records.remove(&pos);
        } else {
            records.insert(pos, value);
        }
    }

    pub fn sample(&self, pos: Pos) -> Block {
        let region = world::region_at(pos);
        if let Some(value) = self
            .edits
            .get(&(self.realm, region))
            .and_then(|e| e.get(&pos))
        {
            return *value;
        }
        self.chunks.get(&region).map_or(Block::Air, |chunk| {
            chunk.get(
                pos[0].rem_euclid(world::SIDE),
                pos[1],
                pos[2].rem_euclid(world::SIDE),
            )
        })
    }

    /// Highest opaque voxel in a loaded column, including the latest construction edits.
    pub fn weather_ceiling(&self, x: i32, z: i32) -> Option<i32> {
        let region = world::region_at([x, 0, z]);
        let chunk = self.chunks.get(&region)?;
        let local_x = x.rem_euclid(world::SIDE);
        let local_z = z.rem_euclid(world::SIDE);
        let column = chunk.column_blocks(local_x, local_z);
        let roof = if let Some(edits) = self
            .edits
            .get(&(self.realm, region))
            .filter(|edits| !edits.is_empty())
        {
            column.iter().enumerate().rposition(|(layer, &base)| {
                let position = [x, world::MIN_Y + layer as i32, z];
                edits.get(&position).copied().unwrap_or(base).opaque()
            })
        } else {
            column.iter().rposition(|block| block.opaque())
        };
        roof.map(|layer| world::MIN_Y + layer as i32)
    }

    pub fn enter(&mut self, realm: Realm) {
        self.realm = realm;
        self.cave = (self.generator >= 2).then(|| world::cave_route(self.seed, realm));
        self.chunks.clear();
    }

    fn edits(&self) -> Vec<Edit> {
        let mut ordered = BTreeMap::new();
        for (&(realm, _), region) in &self.edits {
            let realm_order = Realm::ALL.iter().position(|&r| r == realm).unwrap();
            for (&pos, &block) in region.iter() {
                ordered.insert((realm_order, pos), Edit { realm, pos, block });
            }
        }
        ordered.into_values().collect()
    }
}

pub struct Expedition {
    pub terrain: Terrain,
    pub player: Player,
    pub inventory: Inventory,
    pub vitals: Vitals,
    pub equipment: Equipment,
    caches: HashMap<(Realm, Pos), Cache>,
    workshop: HashMap<Realm, BTreeMap<Pos, Machine>>,
    workshop_ticks: [u8; 3],
    environment_ticks: u64,
    surveyed_caves: [bool; 3],
}

impl Expedition {
    pub fn new(seed: u64) -> Self {
        let mut terrain = Terrain::new(seed, Realm::Lowlands);
        let player = Self::arrival(&mut terrain, false);
        Self {
            terrain,
            player,
            inventory: Inventory::starter(),
            vitals: Vitals::default(),
            equipment: Equipment::default(),
            caches: HashMap::new(),
            workshop: HashMap::new(),
            workshop_ticks: [0; 3],
            environment_ticks: 0,
            surveyed_caves: [false; 3],
        }
    }

    fn arrival(terrain: &mut Terrain, waypost: bool) -> Player {
        let origin = world::spawn(terrain.seed, terrain.realm);
        let spawn = landing(terrain, origin).unwrap_or_else(|| {
            // An inaccessible camp can still be approached from above in survey flight.
            [origin[0], world::MAX_Y, origin[2]]
        });
        let height = spawn[1];
        let mut player = Player::new(vec3(
            spawn[0] as f32 + 0.5,
            height as f32,
            spawn[2] as f32 + 0.5,
        ));
        player.flying = height >= world::MAX_Y;
        player.pitch = match terrain.realm {
            Realm::Lowlands => -0.20,
            Realm::Cinderdeep => -0.06,
            Realm::Skyreach => -0.13,
        };
        if waypost {
            ensure_waypost(terrain, spawn, &player);
        }
        player
    }

    pub fn travel(&mut self, realm: Realm) {
        self.terrain.enter(realm);
        self.player = Self::arrival(&mut self.terrain, true);
    }

    pub fn recover(&mut self) {
        self.player = Self::arrival(&mut self.terrain, false);
        self.vitals = Vitals::default();
    }

    pub fn mine(&mut self, hit: Hit) -> Result<Block, &'static str> {
        let block = self.terrain.sample(hit.block);
        if hit.block[1] <= world::MIN_Y || !block.selectable() {
            return Err("This layer cannot be collected");
        }
        if block == Block::Anchor {
            return Err("Camp Wayposts are fixed in the terrain");
        }
        let cache_key = (self.terrain.realm, hit.block);
        if block == Block::Cache
            && self
                .caches
                .get(&cache_key)
                .is_some_and(|cache| !cache.is_empty())
        {
            return Err("Empty the supply cache before dismantling it");
        }
        let cells = self.workshop.get_mut(&self.terrain.realm);
        if cells
            .as_ref()
            .and_then(|cells| cells.get(&hit.block))
            .is_some_and(|machine| !machine.empty())
        {
            return Err("Empty the machine before dismantling it");
        }
        if self.inventory.insert(block, 1) != 0 {
            return Err("Field kit is full");
        }
        self.caches.remove(&cache_key);
        if let Some(cells) = cells {
            cells.remove(&hit.block);
            if cells.is_empty() {
                self.workshop_ticks[self.terrain.realm as usize] = 0;
            }
        }
        self.terrain.set(hit.block, Block::Air);
        Ok(block)
    }

    pub fn build(&mut self, hit: Hit) -> Result<Block, &'static str> {
        let pos = hit.adjacent;
        if !(world::MIN_Y + 1..world::MAX_Y).contains(&pos[1])
            || self.terrain.sample(pos).selectable()
            || self.player.intersects_voxel(pos)
        {
            return Err("No room to build");
        }
        let block = self
            .inventory
            .consume_selected()
            .ok_or("Belt pocket is empty")?;
        self.terrain.set(pos, block);
        let realm = self.terrain.realm;
        if block == Block::Cache {
            self.caches.entry((realm, pos)).or_default();
        } else if let Some(kind) = MachineKind::from_block(block) {
            let view = self.player.direction();
            let facing = if view.x.abs() > view.z.abs() {
                if view.x < 0.0 {
                    Facing::East
                } else {
                    Facing::West
                }
            } else if view.z < 0.0 {
                Facing::South
            } else {
                Facing::North
            };
            self.workshop
                .entry(realm)
                .or_default()
                .insert(pos, Machine::new(kind, facing));
        }
        Ok(block)
    }

    pub fn cache_inventory(&mut self, pos: Pos) -> Option<(&mut Cache, &mut Inventory)> {
        if self.terrain.sample(pos) != Block::Cache {
            return None;
        }
        let cache = self.caches.entry((self.terrain.realm, pos)).or_default();
        Some((cache, &mut self.inventory))
    }

    pub fn machine_inventory(&mut self, pos: Pos) -> Option<(&mut Machine, &mut Inventory)> {
        let machine = self.workshop.get_mut(&self.terrain.realm)?.get_mut(&pos)?;
        Some((machine, &mut self.inventory))
    }

    pub fn runway_supply(&self, pos: Pos) -> RunwaySupply {
        let realm = self.terrain.realm;
        self.workshop
            .get(&realm)
            .map_or(RunwaySupply::Disconnected, |cells| {
                workshop::runway_supply(realm, pos, cells, &self.caches)
            })
    }

    pub fn nearby_machines(
        &self,
        center: Pos,
        radius: i32,
    ) -> impl Iterator<Item = (&Pos, &Machine)> {
        let [x, y, z] = center;
        self.workshop
            .get(&self.terrain.realm)
            .into_iter()
            .flat_map(move |cells| {
                cells.range([x - radius, i32::MIN, i32::MIN]..=[x + radius, i32::MAX, i32::MAX])
            })
            .filter(move |(pos, _)| (pos[1] - y).abs() <= radius && (pos[2] - z).abs() <= radius)
    }

    pub fn cave_surveyed(&self) -> bool {
        self.surveyed_caves[self.terrain.realm as usize]
    }

    pub fn survey_cave(&mut self) -> Option<&'static str> {
        if self.cave_surveyed() || self.player.flying || !self.player.grounded {
            return None;
        }
        let cave = self.terrain.cave_route()?;
        let chamber = Vec3::from_array(cave.chamber.map(|n| n as f32)) + vec3(0.5, 0.0, 0.5);
        if chamber.distance_squared(self.player.position) > 2.45_f32.powi(2) {
            return None;
        }
        self.surveyed_caves[self.terrain.realm as usize] = true;
        Some(cave.name)
    }

    pub fn environment_step(&mut self) {
        self.environment_ticks = self.environment_ticks.saturating_add(1);
    }

    pub fn light(&self) -> crate::environment::Light {
        crate::environment::light(self.terrain.realm, self.environment_ticks)
    }

    pub fn set_environment_tick_for_review(&mut self, tick: u64) {
        self.environment_ticks = tick;
    }

    pub fn weather(&self) -> crate::environment::Weather {
        crate::environment::weather(
            self.terrain.realm,
            self.terrain.seed,
            self.environment_ticks,
        )
    }

    pub fn workshop_step(&mut self) {
        let realm = self.terrain.realm;
        if let Some(cells) = self
            .workshop
            .get_mut(&realm)
            .filter(|cells| !cells.is_empty())
        {
            let ticks = &mut self.workshop_ticks[realm as usize];
            *ticks += 1;
            if *ticks == WORKSHOP_PULSE_TICKS {
                *ticks = 0;
                workshop::pulse(realm, cells, &mut self.caches);
            }
        }
    }

    pub fn workshop_phase(&self) -> f32 {
        f32::from(self.workshop_ticks[self.terrain.realm as usize])
            / f32::from(WORKSHOP_PULSE_TICKS)
    }

    fn stored_machines(&self) -> Vec<StoredMachine> {
        Realm::ALL
            .iter()
            .filter_map(|&realm| Some((realm, self.workshop.get(&realm)?)))
            .flat_map(|(realm, cells)| {
                cells.iter().map(move |(&pos, machine)| StoredMachine {
                    realm,
                    pos,
                    machine: machine.clone(),
                })
            })
            .collect()
    }

    pub fn forge(&mut self, kind: ToolKind) -> bool {
        if self.equipment.installed() == Some((kind, kind.maximum()))
            || !self.inventory.pay(kind.cost())
        {
            return false;
        }
        self.equipment.equip(kind);
        true
    }

    fn stored_caches(&self) -> Vec<StoredCache> {
        let mut caches: Vec<_> = self
            .caches
            .iter()
            .filter(|(_, cache)| !cache.is_empty())
            .map(|(&(realm, pos), cache)| StoredCache {
                realm,
                pos,
                cache: cache.clone(),
            })
            .collect();
        caches.sort_by_key(|cache| (cache.realm as u8, cache.pos));
        caches
    }

    pub fn lock(path: &Path) -> Result<File, Box<dyn std::error::Error>> {
        let file_name = path.file_name().ok_or("save path must have a filename")?;
        let mut lock_name = file_name.to_os_string();
        lock_name.push(".lock");
        let parent = save_parent(path);
        fs::create_dir_all(parent)?;
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(parent.join(lock_name))?;
        lock.try_lock()?;
        Ok(lock)
    }

    pub fn load(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let save: Save = serde_json::from_reader(BufReader::new(File::open(path)?))?;
        if !(1..=SCHEMA).contains(&save.schema)
            || !(1..=world::GENERATOR_VERSION).contains(&save.generator)
        {
            return Err(
                "this expedition was written with an unsupported save or terrain version".into(),
            );
        }
        if !save.inventory.is_valid()
            || !save.vitals.valid()
            || !save.equipment.valid()
            || save
                .workshop_ticks
                .iter()
                .any(|&ticks| ticks >= WORKSHOP_PULSE_TICKS)
            || save
                .location
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 8_000_000.0)
            || !save.yaw.is_finite()
            || !save.pitch.is_finite()
            || save.pitch.abs() > 1.57
            || save.edits.iter().any(|e| {
                !(world::MIN_Y + 1..world::MAX_Y).contains(&e.pos[1])
                    || [e.pos[0], e.pos[2]]
                        .iter()
                        .any(|v| v.unsigned_abs() > 8_000_002)
            })
        {
            return Err("the expedition contains invalid player, kit, or terrain data".into());
        }
        let mut terrain = Terrain::with_generator(save.seed, save.realm, save.generator);
        let mut cache_blocks = Vec::new();
        let mut machine_blocks = 0;
        for edit in save.edits {
            if edit.block == Block::Cache {
                cache_blocks.push((edit.realm, edit.pos));
            } else if MachineKind::from_block(edit.block).is_some() {
                machine_blocks += 1;
            }
            let key = (edit.realm, world::region_at(edit.pos));
            if Arc::make_mut(terrain.edits.entry(key).or_default())
                .insert(edit.pos, edit.block)
                .is_some()
            {
                return Err("the expedition contains duplicate terrain edits".into());
            }
        }
        let mut caches = HashMap::new();
        for entry in save.caches {
            let at = (entry.realm, world::region_at(entry.pos));
            if !entry.cache.valid()
                || terrain
                    .edits
                    .get(&at)
                    .and_then(|region| region.get(&entry.pos))
                    != Some(&Block::Cache)
                || caches
                    .insert((entry.realm, entry.pos), entry.cache)
                    .is_some()
            {
                return Err("the expedition contains invalid supply cache data".into());
            }
        }
        for cache in cache_blocks {
            caches.entry(cache).or_default();
        }
        if save.workshop.len() != machine_blocks {
            return Err("the workshop records do not match the terrain".into());
        }
        let mut workshop: HashMap<Realm, BTreeMap<Pos, Machine>> = HashMap::new();
        for entry in save.workshop {
            let at = (entry.realm, world::region_at(entry.pos));
            if !entry.machine.valid()
                || terrain
                    .edits
                    .get(&at)
                    .and_then(|region| region.get(&entry.pos))
                    != Some(&entry.machine.kind.block())
                || workshop
                    .entry(entry.realm)
                    .or_default()
                    .insert(entry.pos, entry.machine)
                    .is_some()
            {
                return Err("the expedition contains invalid workshop data".into());
            }
        }
        let mut player = Player::new(Vec3::from_array(save.location));
        player.yaw = save.yaw;
        player.pitch = save.pitch;
        player.flying = save.flying;
        Ok(Self {
            terrain,
            player,
            inventory: save.inventory,
            vitals: save.vitals,
            equipment: save.equipment,
            caches,
            workshop,
            workshop_ticks: save.workshop_ticks,
            environment_ticks: save.environment_ticks,
            surveyed_caves: save.surveyed_caves,
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let parent = save_parent(path);
        fs::create_dir_all(parent)?;
        let mut candidate = tempfile::NamedTempFile::new_in(parent)?;
        {
            let mut writer = BufWriter::new(candidate.as_file_mut());
            serde_json::to_writer(
                &mut writer,
                &Save {
                    schema: SCHEMA,
                    generator: self.terrain.generator_version(),
                    seed: self.terrain.seed,
                    realm: self.terrain.realm,
                    location: self.player.position.to_array(),
                    yaw: self.player.yaw,
                    pitch: self.player.pitch,
                    flying: self.player.flying,
                    inventory: self.inventory.clone(),
                    vitals: self.vitals.clone(),
                    edits: self.terrain.edits(),
                    equipment: self.equipment.clone(),
                    caches: self.stored_caches(),
                    workshop: self.stored_machines(),
                    workshop_ticks: self.workshop_ticks,
                    environment_ticks: self.environment_ticks,
                    surveyed_caves: self.surveyed_caves,
                },
            )?;
            writer.flush()?;
        }
        candidate.as_file().sync_all()?;
        candidate.persist(path)?;
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Ok(())
    }
}

fn ensure_waypost(terrain: &mut Terrain, spawn: Pos, player: &Player) {
    let offsets = [
        (2, 0),
        (-2, 0),
        (0, 2),
        (0, -2),
        (2, 2),
        (-2, 2),
        (2, -2),
        (-2, -2),
    ];
    let mut free = None;
    for (dx, dz) in offsets {
        for dy in [0, -1, 1, -2, 2] {
            let pos = [spawn[0] + dx, spawn[1] + dy, spawn[2] + dz];
            if !(world::MIN_Y + 1..world::MAX_Y).contains(&pos[1]) {
                continue;
            }
            terrain.prepare(world::region_at(pos));
            let block = terrain.sample(pos);
            if !block.is_waypost()
                && (block != Block::Air || !terrain.sample([pos[0], pos[1] - 1, pos[2]]).solid())
            {
                continue;
            }
            let direction = Vec3::from_array(pos.map(|n| n as f32 + 0.5)) - player.eye();
            let visible = raycast(player.eye(), direction, 6.0, |p| {
                if p == pos {
                    Block::Gate
                } else {
                    terrain.sample(p)
                }
            })
            .is_some_and(|hit| hit.block == pos);
            if !visible {
                continue;
            }
            if block.is_waypost() {
                return;
            }
            free.get_or_insert(pos);
        }
    }
    if let Some(pos) = free {
        terrain.set(pos, Block::Anchor);
    }
}

fn save_parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn landing(terrain: &mut Terrain, origin: Pos) -> Option<Pos> {
    for radius in 0_i32..=4 {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx.abs().max(dz.abs()) != radius {
                    continue;
                }
                let [x, z] = [origin[0] + dx, origin[2] + dz];
                terrain.prepare(world::region_at([x, 0, z]));
                for delta in 0_i32..=10 {
                    for dy in [delta, -delta] {
                        let y = origin[1] + dy;
                        if (world::MIN_Y + 1..world::MAX_Y - 1).contains(&y)
                            && terrain.sample([x, y - 1, z]).solid()
                            && terrain.sample([x, y, z]) == Block::Air
                            && terrain.sample([x, y + 1, z]) == Block::Air
                        {
                            return Some([x, y, z]);
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overwrites_save_atomically_and_preserves_realm_edits_and_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested").join("trail.json");
        let p = [-16, 20, -1];
        let mut game = Expedition::new(DEFAULT_SEED);
        game.terrain.set(p, Block::Lamp);
        game.save(&file).unwrap();
        game.travel(Realm::Cinderdeep);
        game.terrain.set(p, Block::Boards);
        game.inventory.click(0, true);
        game.player.yaw = -0.75;
        game.save(&file).unwrap();
        let mut loaded = Expedition::load(&file).unwrap();
        assert_eq!(loaded.terrain.realm, Realm::Cinderdeep);
        assert_eq!(loaded.terrain.sample(p), Block::Boards);
        assert_eq!(loaded.inventory.cursor, game.inventory.cursor);
        assert_eq!(loaded.player.yaw, -0.75);
        loaded.travel(Realm::Lowlands);
        assert_eq!(loaded.terrain.sample(p), Block::Lamp);
    }

    #[test]
    fn legacy_snapshot_loads_with_full_vitals_and_saves_in_current_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.json");
        let game = Expedition::new(DEFAULT_SEED);
        game.save(&path).unwrap();
        let mut data: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        data["schema"] = 1.into();
        data["generator"] = 1.into();
        for field in [
            "vitals",
            "equipment",
            "caches",
            "workshop",
            "workshop_ticks",
            "environment_ticks",
            "surveyed_caves",
        ] {
            data.as_object_mut().unwrap().remove(field);
        }
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();

        let loaded = Expedition::load(&path).unwrap();
        assert_eq!(loaded.vitals.health(), 1.0);
        assert_eq!(loaded.vitals.breath(), 1.0);
        assert_eq!(loaded.player.position, game.player.position);
        assert_eq!(loaded.light(), game.light());
        loaded.save(&path).unwrap();
        let latest: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(latest["schema"], SCHEMA);
        assert_eq!(latest["generator"], 1);
    }

    #[test]
    fn expedition_keeps_a_legacy_generator_on_travel_and_resave() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v1-terrain.json");
        let game = Expedition::new(DEFAULT_SEED);
        game.save(&path).unwrap();
        let mut data: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        data["schema"] = 4.into();
        data["generator"] = 1.into();
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        let mut loaded = Expedition::load(&path).unwrap();
        let absolute = [-23, 9, 17];
        let region = world::region_at(absolute);
        for realm in Realm::ALL {
            loaded.travel(realm);
            loaded.terrain.prepare(region);
            let legacy = world::generate_versioned(DEFAULT_SEED, realm, region, 1);
            let active = &loaded.terrain.chunks[&region];
            for x in 0..world::SIDE {
                for z in 0..world::SIDE {
                    for y in world::MIN_Y..world::MAX_Y {
                        assert_eq!(active.get(x, y, z), legacy.get(x, y, z));
                    }
                }
            }
        }
        loaded.save(&path).unwrap();
        let restored = Expedition::load(&path).unwrap();
        assert_eq!(restored.terrain.generator_version(), 1);
        assert!(game.terrain.generator_version() > restored.terrain.generator_version());
    }

    #[test]
    fn cave_survey_requires_a_grounded_visit_and_persists_by_realm() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("survey.json");
        let mut game = Expedition::new(DEFAULT_SEED);
        let cave = game.terrain.cave_route().unwrap();
        let name = cave.name;
        game.player.position = Vec3::from_array(cave.chamber.map(|n| n as f32));
        game.player.flying = true;
        assert_eq!(game.survey_cave(), None);
        game.player.flying = false;
        assert_eq!(game.survey_cave(), None);
        game.player.grounded = true;
        assert_eq!(game.survey_cave(), Some(name));
        assert_eq!(game.survey_cave(), None);
        game.travel(Realm::Cinderdeep);
        assert!(!game.cave_surveyed());
        game.save(&path).unwrap();
        let mut loaded = Expedition::load(&path).unwrap();
        assert!(!loaded.cave_surveyed());
        loaded.travel(Realm::Lowlands);
        assert!(loaded.cave_surveyed());
    }

    #[test]
    fn weather_cover_tracks_building_edits_and_releases_an_open_roof() {
        let mut terrain = Terrain::new(DEFAULT_SEED, Realm::Lowlands);
        let [x, z] = [-12, 14];
        assert_eq!(terrain.weather_ceiling(x, z), None);
        terrain.prepare(world::region_at([x, 0, z]));
        let base = terrain.weather_ceiling(x, z).unwrap();
        let roof = [x, world::MAX_Y - 1, z];
        assert!(base < roof[1]);
        terrain.set(roof, Block::Boards);
        assert_eq!(terrain.weather_ceiling(x, z), Some(roof[1]));
        terrain.set(roof, Block::Air);
        assert_eq!(terrain.weather_ceiling(x, z), Some(base));
    }

    #[test]
    fn expedition_clock_continues_across_travel_and_loading() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("day-cycle.json");
        let mut game = Expedition::new(DEFAULT_SEED);
        for _ in 0..(crate::SIM_HZ * 180) {
            game.environment_step();
        }
        let lowlands = game.light();
        game.travel(Realm::Skyreach);
        assert_ne!(game.light(), lowlands);
        game.save(&path).unwrap();

        let mut loaded = Expedition::load(&path).unwrap();
        assert_eq!(loaded.light(), game.light());
        loaded.travel(Realm::Lowlands);
        assert_eq!(loaded.light(), lowlands);
        loaded.environment_step();
        assert_ne!(loaded.light(), lowlands);
    }

    #[test]
    fn arrival_posts_work_and_cannot_be_duplicated_as_inventory() {
        let mut game = Expedition::new(DEFAULT_SEED);
        game.travel(Realm::Cinderdeep);
        let post = game
            .terrain
            .edits()
            .into_iter()
            .find(|edit| edit.realm == Realm::Cinderdeep && edit.block == Block::Anchor)
            .unwrap();
        let previous_kit = game.inventory.slots;
        let error = game
            .mine(Hit {
                block: post.pos,
                adjacent: post.pos,
                distance: 2.0,
            })
            .unwrap_err();
        assert_eq!(error, "Camp Wayposts are fixed in the terrain");
        assert_eq!(game.inventory.slots, previous_kit);
        assert_eq!(game.terrain.sample(post.pos), Block::Anchor);
        game.travel(Realm::Skyreach);
        game.travel(Realm::Cinderdeep);
        let count = game
            .terrain
            .edits()
            .into_iter()
            .filter(|edit| edit.realm == Realm::Cinderdeep && edit.block == Block::Anchor)
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn loaded_caches_preserve_realm_and_protect_contents() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cache.json");
        let p = [-16, 20, -1];
        let mut game = Expedition::new(DEFAULT_SEED);
        game.terrain.set(p, Block::Cache);
        let (cache, kit) = game.cache_inventory(p).unwrap();
        cache.store_from_kit(kit, 0);
        let hit = Hit {
            block: p,
            adjacent: p,
            distance: 1.0,
        };
        assert_eq!(
            game.mine(hit),
            Err("Empty the supply cache before dismantling it")
        );
        game.travel(Realm::Cinderdeep);
        game.terrain.set(p, Block::Cache);
        let (cache, kit) = game.cache_inventory(p).unwrap();
        cache.store_from_kit(kit, 2);
        game.save(&file).unwrap();

        let mut restored = Expedition::load(&file).unwrap();
        let (cache, kit) = restored.cache_inventory(p).unwrap();
        assert_eq!(cache.slots[0].unwrap().block, Block::Lamp);
        cache.take_to_kit(kit, 0);
        assert_eq!(restored.mine(hit), Ok(Block::Cache));
        restored.travel(Realm::Lowlands);
        let (cache, _) = restored.cache_inventory(p).unwrap();
        assert_eq!(cache.slots[0].unwrap().block, Block::Boards);
    }

    #[test]
    fn meshing_area_is_an_immutable_snapshot_across_borders() {
        let mut terrain = Terrain::new(DEFAULT_SEED, Realm::Lowlands);
        let pos = [-1, 21, 16];
        terrain.set(pos, Block::Lamp);
        let first = terrain.mesh_area([0, 0]);
        terrain.set(pos, Block::Air);
        let second = terrain.mesh_area([0, 0]);
        assert_eq!(first.sample(pos), Block::Lamp);
        assert_eq!(second.sample(pos), Block::Air);
        terrain.enter(Realm::Skyreach);
        assert_eq!(first.sample(pos), Block::Lamp);
    }

    #[test]
    fn arrival_preparation_reuses_tiles_and_preserves_legacy_edits() {
        let mut terrain = Terrain::with_generator(DEFAULT_SEED, Realm::Cinderdeep, 1);
        let position = [-1, 21, 0];
        let edited = world::region_at(position);
        terrain.set(position, Block::Lamp);
        let existing = Arc::clone(&terrain.chunks[&edited]);
        terrain.prepare_mesh_areas(&[[0, 0], [0, -1], [-1, 0], [-1, -1]]);

        assert_eq!(terrain.chunks.len(), 16);
        assert!(Arc::ptr_eq(&existing, &terrain.chunks[&edited]));
        assert_eq!(terrain.mesh_area([0, 0]).sample(position), Block::Lamp);
        let corner = [1, -2];
        let expected = world::generate_versioned(DEFAULT_SEED, Realm::Cinderdeep, corner, 1);
        for z in 0..world::SIDE {
            for x in 0..world::SIDE {
                assert_eq!(
                    terrain.chunks[&corner].column_blocks(x, z),
                    expected.column_blocks(x, z)
                );
            }
        }
    }

    #[test]
    fn workshop_reload_restores_its_clock_and_compiles_empty_cache_endpoints() {
        use crate::inventory::Stack;
        use crate::workshop::Slot;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("workshop.json");
        let (source, runway, receiver) = ([15, 61, 8], [16, 61, 8], [17, 61, 8]);
        let mut game = Expedition::new(DEFAULT_SEED);
        for (pos, block) in [
            (source, Block::Cache),
            (runway, Block::Runway),
            (receiver, Block::Cache),
        ] {
            game.inventory.slots[0] = Some(Stack { block, count: 1 });
            game.build(Hit {
                block: [pos[0], pos[1] - 1, pos[2]],
                adjacent: pos,
                distance: 0.0,
            })
            .unwrap();
        }
        let (machine, _) = game.machine_inventory(runway).unwrap();
        machine.facing = Facing::West;
        machine.filter = Some(Block::Clay);
        assert_eq!(game.runway_supply(runway), RunwaySupply::Waiting);
        game.cache_inventory(source).unwrap().0.slots[0] = Some(Stack {
            block: Block::Clay,
            count: 2,
        });
        for _ in 0..15 {
            game.workshop_step();
        }
        game.save(&file).unwrap();

        let mut loaded = Expedition::load(&file).unwrap();
        assert_eq!(loaded.workshop_phase(), 0.5);
        assert_eq!(loaded.runway_supply(runway), RunwaySupply::Available);
        for _ in 0..15 {
            loaded.workshop_step();
        }
        assert_eq!(
            loaded
                .machine_inventory(runway)
                .unwrap()
                .0
                .stack(Slot::Output),
            Some(Stack {
                block: Block::Clay,
                count: 1
            })
        );
        assert!(
            loaded
                .mine(Hit {
                    block: runway,
                    adjacent: receiver,
                    distance: 3.0
                })
                .is_err()
        );

        loaded.travel(Realm::Cinderdeep);
        assert_eq!(loaded.runway_supply(runway), RunwaySupply::Disconnected);
        for _ in 0..120 {
            loaded.workshop_step();
        }
        loaded.travel(Realm::Lowlands);
        assert!(loaded.cache_inventory(receiver).unwrap().0.is_empty());
        for _ in 0..30 {
            loaded.workshop_step();
        }
        assert_eq!(
            loaded.cache_inventory(receiver).unwrap().0.slots[0],
            Some(Stack {
                block: Block::Clay,
                count: 1
            })
        );
        loaded.save(&file).unwrap();

        let mut missing: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        missing["workshop"] = serde_json::json!([]);
        fs::write(&file, serde_json::to_vec(&missing).unwrap()).unwrap();
        assert!(Expedition::load(&file).is_err());
    }
}
