//! Deterministic wildlife in small, terrain-checked habitat patches.

mod concealment;
mod rig;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::f32::consts::{PI, TAU};

use macroquad::prelude::*;

use crate::player::raycast;
use crate::session::Terrain;
use crate::world::{self, Block, MAX_Y, MIN_Y, Pos, Realm};

use concealment::View;

const SLOTS: usize = 2;
const STEP: f32 = 1.0 / 60.0;
const SURVEY_TICKS: u64 = 30;
const SURVEY_FINALISTS: usize = 4;
const EYE_HEIGHT: f32 = 1.62;
const SHY_DISTANCE: f32 = 3.15;
const SAFE_DISTANCE: f32 = 4.65;
const LEASH: f32 = 3.15;
const KILN_WIDTH_SCALE: f32 = 0.81;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundFaunaObservation {
    pub position: Vec3,
    pub look_at: Vec3,
    pub state: GroundFaunaState,
    pub species: &'static str,
}

pub struct GroundFauna {
    // The survey focus can move independently of each animal's home site.
    site: Option<Site>,
    animals: [Option<Animal>; SLOTS],
    last_player: Option<Vec3>,
    tick: u64,
    accumulator: f64,
    mesh: RefCell<Mesh>,
}

impl GroundFauna {
    pub fn new() -> Self {
        Self {
            site: None,
            animals: [None; SLOTS],
            last_player: None,
            tick: 0,
            accumulator: 0.0,
            mesh: RefCell::new(Mesh {
                vertices: Vec::with_capacity(rig::VERTEX_BUDGET),
                indices: Vec::with_capacity(rig::VERTEX_BUDGET),
                texture: None,
            }),
        }
    }

    pub fn clear(&mut self) {
        self.site = None;
        self.animals.fill(None);
        self.last_player = None;
        self.tick = 0;
        self.accumulator = 0.0;
    }

    /// Advance with delta seconds and the player's foot position after chunks are prepared.
    pub fn tick(&mut self, dt: f32, player: Vec3, terrain: &Terrain) {
        if dt <= 0.0 || !dt.is_finite() || !player.is_finite() {
            return;
        }
        if self
            .site
            .is_some_and(|site| site.key != (terrain.seed, terrain.realm))
        {
            self.clear();
        }
        self.accumulator += f64::from(dt.min(0.25));
        while self.accumulator >= f64::from(STEP) {
            self.fixed_step(player, terrain);
            self.accumulator -= f64::from(STEP);
        }
    }

    fn fixed_step(&mut self, player: Vec3, terrain: &Terrain) {
        let arrival = Site::arrival(terrain);
        let at_arrival = arrival.near(player, 23.0, 9.0);
        let site = self
            .site
            .filter(|site| {
                (site.arrival || !at_arrival)
                    && site.near(player, if site.arrival { 29.0 } else { 23.0 }, 11.0)
            })
            .unwrap_or_else(|| {
                if at_arrival {
                    arrival
                } else {
                    Site::local(player, terrain)
                }
            });
        // Camp animals are part of the opening vista. Subsequent admissions,
        // including a return to camp or a refill after mining, must be hidden.
        let opening_camp = self.site.is_none() && site.arrival;
        self.site = Some(site);
        let previous = self.last_player.replace(player).unwrap_or(player);
        let view = View::new(previous, player);
        let surveying = self.tick.is_multiple_of(SURVEY_TICKS);
        let species = Species::of(site.key.1);
        for slot in 0..SLOTS {
            let neighbor = self.animals[1 - slot].map(|animal| animal.position);
            let animal = &mut self.animals[slot];
            if let Some(active) = animal {
                if footing(terrain, species, active.position, active.position).is_none() {
                    *animal = None;
                    continue;
                }
                if !surveying
                    || active.site == site
                    || !view.hides(terrain, species, active.position)
                {
                    active.advance(terrain, species, player, neighbor);
                    continue;
                }
            }
            if surveying {
                let concealment = (!opening_camp).then_some(view);
                *animal = survey(terrain, site, species, slot, neighbor, player, concealment)
                    .map(|home| Animal::new(site, species, slot, home));
            }
        }
        self.tick = self.tick.wrapping_add(1);
    }

    /// Return the nearest active animal, with a torso aim point and its current behavior.
    pub fn nearest_observation(&self, player: Vec3) -> Option<GroundFaunaObservation> {
        if !player.is_finite() {
            return None;
        }
        let species = Species::of(self.site?.key.1);
        let animal = self.animals.iter().flatten().min_by(|a, b| {
            a.position
                .distance_squared(player)
                .total_cmp(&b.position.distance_squared(player))
        })?;
        let (name, height) = match species {
            Species::Reedcrown => ("Reedcrown", 0.78),
            Species::Kilnback => ("Kilnback", 0.36),
            Species::Spindler => ("Spindler", 0.50),
        };
        Some(GroundFaunaObservation {
            position: animal.position,
            look_at: animal.position + Vec3::Y * height,
            state: animal.state,
            species: name,
        })
    }

    /// Submit both animals and their contact shadows with the 3D camera active.
    pub fn draw(&self, lighting: impl Fn(Vec3) -> Vec3) {
        let Some(site) = self.site else { return };
        let species = Species::of(site.key.1);
        let mut mesh = self.mesh.borrow_mut();
        mesh.vertices.clear();
        mesh.indices.clear();
        for animal in self.animals.iter().flatten() {
            rig::shadow(&mut mesh.vertices, species, animal.position);
        }
        for animal in self.animals.iter().flatten() {
            let chest = animal.position + Vec3::Y * (0.50 * species.bounds().y);
            rig::assemble(&mut mesh.vertices, species, animal, lighting(chest));
        }
        if !mesh.vertices.is_empty() {
            let count = mesh.vertices.len() as u16;
            mesh.indices.extend(0..count);
            draw_mesh(&mesh);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Species {
    Reedcrown,
    Kilnback,
    Spindler,
}

impl Species {
    fn of(realm: Realm) -> Self {
        match realm {
            Realm::Lowlands => Self::Reedcrown,
            Realm::Cinderdeep => Self::Kilnback,
            Realm::Skyreach => Self::Spindler,
        }
    }

    // Collision envelopes cover the full pose through any turn, including probes and tails.
    fn bounds(self) -> Vec2 {
        match self {
            Self::Reedcrown => vec2(0.94, 1.68),
            Self::Kilnback => vec2(0.90, 0.99),
            Self::Spindler => vec2(1.18, 1.26),
        }
    }

    fn support_radius(self) -> f32 {
        match self {
            Self::Reedcrown => 0.69,
            Self::Kilnback => 0.85,
            Self::Spindler => 0.75,
        }
    }

    fn speed(self) -> f32 {
        match self {
            Self::Reedcrown => 0.86,
            Self::Kilnback => 0.59,
            Self::Spindler => 1.00,
        }
    }

    fn stride(self) -> f32 {
        match self {
            Self::Reedcrown => 0.78,
            Self::Kilnback => 0.59 * KILN_WIDTH_SCALE,
            Self::Spindler => 0.76,
        }
    }

    fn habitat(self, block: Block) -> f32 {
        match (self, block) {
            (Self::Reedcrown, Block::Grass | Block::Sand | Block::Clay)
            | (Self::Kilnback, Block::Basalt | Block::Slate | Block::Ember)
            | (Self::Spindler, Block::Chalk | Block::Grass) => 0.45,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Site {
    origin: Vec3,
    key: (u64, Realm),
    arrival: bool,
}

impl Site {
    fn arrival(terrain: &Terrain) -> Self {
        let [x, y, z] = world::spawn(terrain.seed, terrain.realm);
        Self {
            origin: vec3(x as f32 + 0.5, y as f32, z as f32 + 0.5),
            key: (terrain.seed, terrain.realm),
            arrival: true,
        }
    }

    fn local(player: Vec3, terrain: &Terrain) -> Self {
        let [x, y, z] = voxel(player);
        Self {
            origin: vec3(
                (x.div_euclid(16) * 16 + 8) as f32 + 0.5,
                (y.div_euclid(4) * 4 + 2) as f32,
                (z.div_euclid(16) * 16 + 8) as f32 + 0.5,
            ),
            key: (terrain.seed, terrain.realm),
            arrival: false,
        }
    }

    fn near(self, player: Vec3, radius: f32, height: f32) -> bool {
        let offset = player - self.origin;
        offset.xz().length_squared() <= radius * radius && offset.y.abs() <= height
    }

    fn route_clear(self, species: Species, position: Vec3) -> bool {
        if !self.arrival {
            return true;
        }
        let offset = (position - self.origin).xz();
        offset.x.abs() >= 1.55 + species.bounds().x && offset.length_squared() >= 3.7f32.powi(2)
    }

    fn random(self, slot: usize) -> Random {
        let [x, y, z] = voxel(self.origin);
        Random(
            self.key.0
                ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ (y as u64).wrapping_mul(0xD1B5_4A32_D192_ED03)
                ^ (z as u64).wrapping_mul(0x94D0_49BB_1331_11EB)
                ^ (self.key.1 as u64 + 1).wrapping_mul(0xA076_1D64_78BD_642F)
                ^ (slot as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9),
        )
    }
}

fn voxel(p: Vec3) -> Pos {
    p.floor().as_ivec3().to_array()
}

fn footing(terrain: &Terrain, species: Species, a: Vec3, b: Vec3) -> Option<Block> {
    let reach = Vec3::new(species.bounds().x, 0.0, species.bounds().x);
    let [x0, y, z0] = voxel(a.min(b) - reach);
    let [x1, top, z1] = voxel(a.max(b) + reach + Vec3::Y * species.bounds().y);
    if a.y != b.y || y <= MIN_Y || top >= MAX_Y {
        return None;
    }
    let low = a.min(b).xz();
    let high = a.max(b).xz();
    let outer = species.bounds().x.powi(2);
    let support = species.support_radius().powi(2);
    for z in z0..=z1 {
        for x in x0..=x1 {
            let corner = vec2(x as f32, z as f32);
            let gap = (corner - high)
                .max(low - corner - Vec2::ONE)
                .max(Vec2::ZERO);
            let distance = gap.length_squared();
            if distance > outer {
                continue;
            }
            if !terrain.chunks.contains_key(&world::region_at([x, y, z]))
                || (distance <= support && !terrain.sample([x, y - 1, z]).solid())
                || (y..=top).any(|h| obstructs(terrain.sample([x, h, z])))
            {
                return None;
            }
        }
    }
    let [x, _, z] = voxel(b);
    Some(terrain.sample([x, y - 1, z]))
}

fn obstructs(block: Block) -> bool {
    block.solid() || block == Block::Water
}

fn natural_ground(block: Block) -> bool {
    matches!(
        block,
        Block::Grass
            | Block::Dirt
            | Block::Stone
            | Block::Sand
            | Block::Clay
            | Block::Basalt
            | Block::Ember
            | Block::Chalk
            | Block::Slate
    )
}

fn visible(terrain: &Terrain, eye: Vec3, target: Vec3) -> bool {
    let ray = target - eye;
    let distance = ray.length();
    distance > 0.0
        && raycast(eye, ray, distance, |pos| {
            if terrain.chunks.contains_key(&world::region_at(pos))
                && !obstructs(terrain.sample(pos))
            {
                Block::Air
            } else {
                Block::Stone
            }
        })
        .is_none()
}

fn sheltered(terrain: &Terrain, p: Vec3) -> bool {
    let [x, y, z] = voxel(p);
    terrain.weather_ceiling(x, z).is_some_and(|ceiling| {
        (y + 1..=ceiling.min(y + 7)).any(|h| terrain.sample([x, h, z]).opaque())
    })
}

fn survey(
    terrain: &Terrain,
    site: Site,
    species: Species,
    slot: usize,
    neighbor: Option<Vec3>,
    player: Vec3,
    concealment: Option<View>,
) -> Option<Vec3> {
    let mut random = site.random(slot);
    let mut best = [None; SURVEY_FINALISTS];
    let ranked = if concealment.is_some() {
        &mut best[..]
    } else {
        &mut best[..1]
    };
    let arrival_eye = site.origin + Vec3::Y * EYE_HEIGHT;
    let sign = if slot == 0 { -1.0 } else { 1.0 };
    // Prefer the entrance vista. A steep or obstructed clearing can use the side terraces.
    let count = if site.arrival { 231 } else { 96 };
    for index in 0..count {
        let offset = if site.arrival {
            let side = 2.72 + (index % 11) as f32 * 0.69;
            let depth = 1.8 + (index / 11) as f32 * 0.78;
            let depth = if index / 11 < 10 { depth } else { 8.6 - depth };
            vec2(
                sign * side + random.range(-0.2, 0.2),
                depth + random.range(-0.2, 0.2),
            )
        } else {
            let angle = random.range(0.0, TAU);
            vec2(angle.sin(), angle.cos()) * random.range(3.0, 12.0)
        };
        let target = site.origin + vec3(offset.x, 0.0, offset.y);
        if !site.route_clear(species, target)
            || neighbor
                .is_some_and(|other| other.xz().distance_squared(target.xz()) < 3.3f32.powi(2))
        {
            continue;
        }
        let [x, y, z] = voxel(target);
        if !((MIN_Y - 4)..=(MAX_Y + 7)).contains(&y)
            || !terrain.chunks.contains_key(&world::region_at([x, y, z]))
        {
            continue;
        }
        for dy in [0, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, -7, -8] {
            let p = target + Vec3::Y * dy as f32;
            let surface = terrain.sample([x, y + dy - 1, z]);
            if !natural_ground(surface) || player.distance_squared(p) < SHY_DISTANCE.powi(2) {
                continue;
            }
            let mut score =
                species.habitat(surface) - offset.length() * 0.34 - (dy as f32).abs() * 0.43;
            if site.arrival {
                let body = p + Vec3::Y * (species.bounds().y * 0.58);
                let sight = body - arrival_eye;
                let near_view = sight.z > 0.0
                    && sight.x.abs() < sight.z * 1.14
                    && (sight.y + sight.z * 0.14).abs() < sight.z * 0.66;
                score += if near_view { 1.45 } else { -0.75 };
                if !visible(terrain, arrival_eye, body) {
                    continue;
                }
            }
            if ranked
                .last()
                .unwrap()
                .is_some_and(|(previous, _)| score + 2.15 <= previous)
                || footing(terrain, species, p, p).is_none()
            {
                continue;
            }
            if [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z]
                .into_iter()
                .any(|dir| can_move(terrain, site, species, p, p + dir * 1.05, neighbor))
            {
                score += 2.15;
            }
            if let Some(index) = ranked
                .iter()
                .position(|entry| entry.is_none_or(|(previous, _)| score > previous))
            {
                ranked[index..].rotate_right(1);
                ranked[index] = Some((score, p));
            }
        }
    }
    ranked
        .iter()
        .flatten()
        .map(|&(_, position)| position)
        .find(|&position| concealment.is_none_or(|view| view.hides(terrain, species, position)))
}

/// Initial pose targets for the generated arrival, in slot order, after local chunks are ready.
/// Seed 67309 has encounters in all three realms on a fresh expedition.
pub fn arrival_encounters(terrain: &Terrain) -> [Option<Vec3>; SLOTS] {
    let site = Site::arrival(terrain);
    let species = Species::of(terrain.realm);
    let first = survey(terrain, site, species, 0, None, site.origin, None);
    [
        first,
        survey(terrain, site, species, 1, first, site.origin, None),
    ]
}

#[derive(Clone, Copy)]
struct Random(u64);

impl Random {
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let a = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let b = (a ^ (a >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        lo + (hi - lo) * (((b ^ (b >> 31)) >> 40) as f32 / (1 << 24) as f32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundFaunaState {
    Forage,
    Sense,
    Move,
    Alert,
    BackAway,
    Shelter,
}

#[derive(Clone, Copy)]
struct Animal {
    site: Site,
    home: Vec3,
    position: Vec3,
    goal: Vec3,
    yaw: f32,
    age: f32,
    remaining: f32,
    gait: f32,
    motion: f32,
    feeding: f32,
    alarm: f32,
    cover: f32,
    state: GroundFaunaState,
    random: Random,
}

impl Animal {
    fn new(site: Site, species: Species, slot: usize, home: Vec3) -> Self {
        let mut random = site.random(slot);
        let side = if slot == 0 { 1.0 } else { -1.0 };
        let toward_arrival = heading((site.origin - home).xz());
        Self {
            site,
            home,
            position: home,
            goal: home,
            yaw: toward_arrival + side * random.range(0.65, 1.02),
            age: random.range(0.0, 2.0),
            remaining: match species {
                Species::Reedcrown => random.range(1.25, 1.65),
                Species::Kilnback => random.range(1.80, 2.35),
                Species::Spindler => random.range(0.90, 1.25),
            },
            gait: random.range(0.0, 1.0),
            motion: 0.0,
            feeding: 0.78,
            alarm: 0.0,
            cover: 0.0,
            state: GroundFaunaState::Forage,
            random,
        }
    }

    fn enter(&mut self, state: GroundFaunaState, duration: f32) {
        self.state = state;
        self.remaining = duration;
    }

    fn advance(
        &mut self,
        terrain: &Terrain,
        species: Species,
        player: Vec3,
        neighbor: Option<Vec3>,
    ) {
        self.age = (self.age + STEP) % 600.0;
        self.remaining -= STEP;
        let to_player = player - self.position;
        let distance = to_player.xz().length();
        let arrives_near = to_player.y.abs() < 1.65;
        let alarmed = arrives_near
            && distance < SHY_DISTANCE
            && visible(
                terrain,
                player + Vec3::Y * EYE_HEIGHT,
                self.position + Vec3::Y * 0.48,
            );
        let constrained = arrives_near && distance < SAFE_DISTANCE;
        if alarmed
            && matches!(
                self.state,
                GroundFaunaState::Forage | GroundFaunaState::Sense | GroundFaunaState::Move
            )
        {
            let reaction = match species {
                Species::Reedcrown => 0.46,
                Species::Kilnback => 0.68,
                Species::Spindler => 0.31,
            };
            self.enter(GroundFaunaState::Alert, reaction);
        }

        if self.remaining <= 0.0 {
            match self.state {
                GroundFaunaState::Forage => {
                    let pause = self.random.range(0.85, 1.45);
                    self.enter(GroundFaunaState::Sense, pause);
                }
                GroundFaunaState::Sense => self.set_out(terrain, species, player, neighbor, false),
                GroundFaunaState::Alert => self.set_out(terrain, species, player, neighbor, true),
                GroundFaunaState::Move => {
                    let pause = self.random.range(1.6, 3.75);
                    self.enter(
                        if sheltered(terrain, self.position) {
                            GroundFaunaState::Shelter
                        } else {
                            GroundFaunaState::Forage
                        },
                        pause,
                    );
                }
                GroundFaunaState::Shelter | GroundFaunaState::BackAway if constrained => {
                    self.set_out(terrain, species, player, neighbor, true);
                }
                GroundFaunaState::BackAway | GroundFaunaState::Shelter => {
                    self.enter(GroundFaunaState::Sense, 1.15)
                }
            }
        }

        let mut moved = 0.0;
        match self.state {
            GroundFaunaState::Alert => self.turn(heading(to_player.xz()), 5.8),
            GroundFaunaState::Move | GroundFaunaState::BackAway => {
                let back = self.state == GroundFaunaState::BackAway;
                let path = (self.goal - self.position).xz();
                let direction = path.normalize_or_zero();
                let wanted = heading(if back { -direction } else { direction });
                self.turn(wanted, if back { 5.8 } else { 3.8 });
                let speed = species.speed() * if back { 0.86 } else { 1.0 };
                if path.length_squared() < 0.025f32.powi(2) {
                    self.remaining = 0.0;
                } else if angle_delta(self.yaw, wanted).abs() < 0.55 {
                    let step = direction * path.length().min(speed * STEP);
                    let next = self.position + vec3(step.x, 0.0, step.y);
                    if can_move(terrain, self.site, species, self.position, next, neighbor)
                        && (!arrives_near
                            || (next - player).xz().length_squared() > 1.25f32.powi(2)
                            || (next - player).xz().length_squared() >= distance * distance)
                    {
                        self.position = next;
                        moved = step.length();
                        let cycle = moved / species.stride();
                        self.gait = (self.gait + if back { -cycle } else { cycle }).rem_euclid(1.0);
                    } else {
                        self.remaining = 0.0;
                    }
                }
            }
            _ => {}
        }

        let active = if moved > 0.0 { 1.0 } else { 0.0 };
        let feeding = f32::from(self.state == GroundFaunaState::Forage);
        let alarm = f32::from(matches!(
            self.state,
            GroundFaunaState::Alert | GroundFaunaState::BackAway
        ));
        let cover = f32::from(self.state == GroundFaunaState::Shelter);
        self.motion = ease(self.motion, active, 10.0);
        self.feeding = ease(self.feeding, feeding, 5.0);
        self.alarm = ease(self.alarm, alarm, 8.0);
        self.cover = ease(self.cover, cover, 4.2);
    }

    fn turn(&mut self, yaw: f32, speed: f32) {
        self.yaw += angle_delta(self.yaw, yaw).clamp(-speed * STEP, speed * STEP);
    }

    fn set_out(
        &mut self,
        terrain: &Terrain,
        species: Species,
        player: Vec3,
        neighbor: Option<Vec3>,
        retreat: bool,
    ) {
        let mut best = None;
        let away = (self.position - player).xz();
        let away_yaw = heading(away);
        let start = if retreat {
            away_yaw
        } else {
            self.random.range(-PI, PI)
        };
        let length = self.random.range(1.65, 2.50);
        for i in 0..12 {
            let angle = start + i as f32 * TAU / 12.0;
            let direction = vec2(angle.sin(), angle.cos());
            let away_score = direction.dot(away.normalize_or_zero());
            if retreat && away_score < 0.20 {
                continue;
            }
            for travel in [length, length * 0.55] {
                let goal = self.position + vec3(direction.x, 0.0, direction.y) * travel;
                if goal.xz().distance_squared(self.home.xz()) > LEASH * LEASH
                    || !can_move(terrain, self.site, species, self.position, goal, neighbor)
                {
                    continue;
                }
                let score = travel - i as f32 * 0.095
                    + if retreat {
                        away_score + f32::from(sheltered(terrain, goal)) * 0.85
                    } else {
                        0.0
                    };
                if best.is_none_or(|(previous, _)| score > previous) {
                    best = Some((score, goal));
                }
            }
        }
        if let Some((_, goal)) = best {
            self.goal = goal;
            let timeout = self.position.distance(goal) / (species.speed() * 0.86) + 1.4;
            self.enter(
                if retreat {
                    GroundFaunaState::BackAway
                } else {
                    GroundFaunaState::Move
                },
                timeout,
            );
        } else {
            let pause = self.random.range(1.10, 1.85);
            self.enter(
                if retreat {
                    GroundFaunaState::Shelter
                } else {
                    GroundFaunaState::Forage
                },
                pause,
            );
        }
    }
}

fn can_move(
    terrain: &Terrain,
    site: Site,
    species: Species,
    from: Vec3,
    to: Vec3,
    neighbor: Option<Vec3>,
) -> bool {
    if !site.route_clear(species, to) {
        return false;
    }
    if let Some(neighbor) = neighbor
        && (neighbor.y - to.y).abs() < species.bounds().y
    {
        let path = (to - from).xz();
        let along = (neighbor - from).xz().dot(path) / path.length_squared();
        let closest = from.xz() + path * along.clamp(0.0, 1.0);
        if closest.distance_squared(neighbor.xz()) < (2.0 * species.bounds().x).powi(2) {
            return false;
        }
    }
    footing(terrain, species, from, to).is_some()
}

fn heading(direction: Vec2) -> f32 {
    direction.x.atan2(direction.y)
}

fn angle_delta(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

fn ease(value: f32, target: f32, speed: f32) -> f32 {
    value + (target - value) * (speed * STEP)
}
