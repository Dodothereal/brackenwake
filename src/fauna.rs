//! Local flight circuits and faceted, articulated wildlife for the three realms.

use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};

use macroquad::prelude::*;

use crate::session::Terrain;
use crate::world::{self, Block, MAX_Y, MIN_Y, Pos, Realm};

const FLOCK: usize = 3;
const SURVEY_INTERVAL: f32 = 0.45;
const LOOK_AHEAD: f32 = 0.18;
const ROUTE_SAMPLES: usize = 40;
const EYE_HEIGHT: f32 = 1.62;

pub struct Fauna {
    site: Option<Site>,
    slots: [Option<Flight>; FLOCK],
    last_tick: Option<f32>,
    clock: f32,
    next_survey: f32,
    rigs: [Rig; 3],
    frame: RefCell<Mesh>,
}

impl Fauna {
    pub fn new() -> Self {
        let rigs = [marsh_kite(), cinder_moth(), veil_ray()];
        let capacity = FLOCK * rigs.iter().map(Rig::vertex_count).max().unwrap();
        Self {
            site: None,
            slots: [None; FLOCK],
            last_tick: None,
            clock: 0.0,
            next_survey: 0.0,
            rigs,
            frame: RefCell::new(Mesh {
                vertices: Vec::with_capacity(capacity),
                indices: Vec::with_capacity(capacity),
                texture: None,
            }),
        }
    }

    pub fn clear(&mut self) {
        self.site = None;
        self.slots.fill(None);
        self.last_tick = None;
        self.clock = 0.0;
        self.next_survey = 0.0;
    }

    /// Advance with the scene's elapsed time in seconds and the player's foot position.
    /// Call after the local terrain chunks have been prepared.
    pub fn tick(&mut self, time: f32, player: Vec3, terrain: &Terrain) {
        if !time.is_finite() || !player.is_finite() {
            return;
        }
        let arrival = Site::arrival_near(player, terrain);
        if !self
            .site
            .is_some_and(|site| site.still_near(player, terrain, arrival.is_some()))
        {
            self.clear();
            self.site = Some(arrival.unwrap_or_else(|| Site::local(player, terrain)));
        }
        let site = self.site.unwrap();
        let dt = self
            .last_tick
            .map_or(0.0, |last| (time - last).clamp(0.0, LOOK_AHEAD));
        self.last_tick = Some(time);
        self.clock += dt;

        for slot in &mut self.slots {
            if let Some(flight) = slot {
                let before = flight.position(flight.age);
                flight.age += dt;
                // Check the swept interval even after a slow frame. A changed or unloaded
                // habitat can be surveyed again once there is a clear circuit through it.
                let here = flight.position(flight.age);
                let ahead = flight.position(flight.age + LOOK_AHEAD);
                let low = before.min(here).min(ahead);
                let high = before.max(here).max(ahead);
                if !airspace(terrain, low, high, site.species, 0.10) {
                    *slot = None;
                }
            }
        }
        if self.clock >= self.next_survey {
            self.next_survey = self.clock + SURVEY_INTERVAL;
            for (index, slot) in self.slots.iter_mut().enumerate() {
                if slot.is_none() {
                    *slot = survey(terrain, site, index);
                }
            }
        }
    }

    /// Submit opaque wildlife with the scene's 3D camera and default material active.
    pub fn draw(&self, time: f32, lighting: impl Fn(Vec3) -> Vec3) {
        let Some(site) = self.site else { return };
        let since_tick = self.last_tick.map_or(0.0, |last| time - last);
        let extra = if since_tick.is_finite() {
            since_tick.clamp(0.0, 0.025)
        } else {
            0.0
        };
        let rig = &self.rigs[site.species as usize];
        let mut frame = self.frame.borrow_mut();
        frame.vertices.clear();
        for flight in self.slots.iter().flatten() {
            let pose = flight.pose(flight.age + extra);
            let ambient = lighting(pose.body.transform_point3(Vec3::ZERO));
            let first = frame.vertices.len();
            rig.assemble(&mut frame.vertices, pose);
            if ambient != Vec3::ONE {
                for vertex in &mut frame.vertices[first..] {
                    for (color, tint) in vertex.color[..3].iter_mut().zip(ambient.to_array()) {
                        *color = (f32::from(*color) * tint).round() as u8;
                    }
                }
            }
        }
        if !frame.vertices.is_empty() {
            let count = frame.vertices.len() as u16;
            frame.indices.clear();
            frame.indices.extend(0..count);
            draw_mesh(&frame);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Species {
    Kite,
    Moth,
    Ray,
}

impl Species {
    fn of(realm: Realm) -> Self {
        match realm {
            Realm::Lowlands => Self::Kite,
            Realm::Cinderdeep => Self::Moth,
            Realm::Skyreach => Self::Ray,
        }
    }

    fn clearance(self) -> Vec3 {
        // Enclose the articulated model through a complete bank and stroke.
        match self {
            Self::Kite => vec3(2.28, 1.80, 2.28),
            Self::Moth => vec3(1.86, 1.81, 1.86),
            Self::Ray => vec3(2.94, 2.04, 2.94),
        }
    }

    fn home_height(self) -> f32 {
        match self {
            Self::Kite => 0.95,
            Self::Moth => 0.65,
            Self::Ray => 2.10,
        }
    }

    fn circuit(self) -> (Vec2, f32) {
        match self {
            Self::Kite => (vec2(3.55, 2.45), 10.1),
            Self::Moth => (vec2(2.10, 1.72), 6.6),
            Self::Ray => (vec2(3.92, 2.32), 13.0),
        }
    }

    fn affinity(self, surface: Block) -> f32 {
        match (self, surface) {
            (Self::Kite, Block::Water) | (Self::Moth, Block::Ember) | (Self::Ray, Block::Air) => {
                1.0
            }
            (Self::Kite, Block::Sand | Block::Clay)
            | (Self::Moth, Block::Slate)
            | (Self::Ray, Block::Chalk | Block::Crystal) => 0.65,
            (Self::Kite, Block::Grass) | (Self::Moth, Block::Basalt) => 0.38,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy)]
struct Site {
    origin: Vec3,
    key: (u64, Realm),
    arrival: bool,
    species: Species,
}

impl Site {
    fn arrival_near(player: Vec3, terrain: &Terrain) -> Option<Self> {
        let [x, y, z] = world::spawn(terrain.seed, terrain.realm);
        let origin = vec3(x as f32 + 0.5, y as f32, z as f32 + 0.5);
        let delta = player - origin;
        (horizontal(delta).length_squared() <= 26.0f32.powi(2) && delta.y.abs() <= 13.0)
            .then(|| Self::new(origin, terrain, true))
    }

    fn local(player: Vec3, terrain: &Terrain) -> Self {
        Self::new(player.floor() + vec3(0.5, 0.0, 0.5), terrain, false)
    }

    fn new(origin: Vec3, terrain: &Terrain, arrival: bool) -> Self {
        Self {
            origin,
            key: (terrain.seed, terrain.realm),
            arrival,
            species: Species::of(terrain.realm),
        }
    }

    fn still_near(self, player: Vec3, terrain: &Terrain, at_arrival: bool) -> bool {
        let offset = player - self.origin;
        self.key == (terrain.seed, terrain.realm)
            && (self.arrival || !at_arrival)
            && horizontal(offset).length_squared() <= 36.0f32.powi(2)
            && offset.y.abs() <= 19.0
    }
}

fn horizontal(p: Vec3) -> Vec2 {
    vec2(p.x, p.z)
}

fn voxel(p: Vec3) -> Pos {
    p.floor().as_ivec3().to_array()
}

fn obstructs(block: Block) -> bool {
    block.solid() || block == Block::Water
}

fn airspace(terrain: &Terrain, a: Vec3, b: Vec3, species: Species, pad: f32) -> bool {
    let radius = species.clearance() + Vec3::splat(pad);
    let low = voxel(a.min(b) - radius);
    let high = voxel(a.max(b) + radius);
    if low[1] < MIN_Y || high[1] >= MAX_Y {
        return false;
    }
    let [rx0, rz0] = world::region_at(low);
    let [rx1, rz1] = world::region_at(high);
    for rx in rx0..=rx1 {
        for rz in rz0..=rz1 {
            if !terrain.chunks.contains_key(&[rx, rz]) {
                return false;
            }
        }
    }
    for y in low[1]..=high[1] {
        for z in low[2]..=high[2] {
            for x in low[0]..=high[0] {
                if obstructs(terrain.sample([x, y, z])) {
                    return false;
                }
            }
        }
    }
    true
}

fn surface_below(terrain: &Terrain, target: Vec3) -> (f32, Block) {
    let [x, y, z] = voxel(target);
    for y in ((y - 28).max(MIN_Y)..=(y + 2).min(MAX_Y - 1)).rev() {
        let block = terrain.sample([x, y, z]);
        if obstructs(block) {
            return ((y + 1) as f32, block);
        }
    }
    (MIN_Y as f32, Block::Air)
}

fn line_of_sight(terrain: &Terrain, eye: Vec3, target: Vec3) -> bool {
    let steps = ((target - eye).length() * 3.0).ceil() as u32;
    (1..steps)
        .all(|step| !obstructs(terrain.sample(voxel(eye.lerp(target, step as f32 / steps as f32)))))
}

fn survey(terrain: &Terrain, site: Site, slot: usize) -> Option<Flight> {
    // Stagger the circuits across the arrival cone and open with an oblique pass.
    let lanes = [vec2(-0.2, 13.7), vec2(7.5, 19.7), vec2(-8.1, 24.0)];
    let offsets = [Vec2::ZERO, vec2(-1.5, 1.7), vec2(1.7, -1.3), vec2(0.8, 2.8)];
    let [x, y, z] = voxel(site.origin);
    let mut random = Seed(
        site.key.0
            ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (y as u64).wrapping_mul(0xD1B5_4A32_D192_ED03)
            ^ (z as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ (site.species as u64 + 1).wrapping_mul(0x94D0_49BB_1331_11EB)
            ^ (slot as u64 + 1).wrapping_mul(0xA076_1D64_78BD_642F),
    );
    let (radius, period) = site.species.circuit();
    let template = Flight {
        species: site.species,
        center: Vec3::ZERO,
        radius: radius * random.range(0.87, 1.09),
        period: period * random.range(0.87, 1.15),
        start: FRAC_PI_2 + random.range(0.42, 0.76) * if slot == 1 { -1.0 } else { 1.0 },
        direction: if random.unit() < 0.5 { -1.0 } else { 1.0 },
        accent: random.range(0.0, TAU),
        age: 0.0,
    };
    let jitter = vec2(random.range(-0.8, 0.8), random.range(-0.7, 0.7));
    let eye = site.origin + Vec3::Y * EYE_HEIGHT;
    let mut best = None;
    for (index, offset) in offsets.into_iter().enumerate() {
        let lane = lanes[slot] + offset + jitter;
        let target = site.origin + vec3(lane.x, site.species.home_height(), lane.y);
        if !terrain
            .chunks
            .contains_key(&world::region_at(voxel(target)))
        {
            continue;
        }
        let (surface, block) = surface_below(terrain, target);
        let height = target.y.max(surface + site.species.clearance().y + 0.95);
        for lift in [0.0, 2.1, -2.0, 4.0] {
            let flight = Flight {
                center: target.with_y(height + lift),
                ..template
            };
            let first = flight.position(0.0);
            if site.arrival && !line_of_sight(terrain, eye, first) {
                continue;
            }
            let score = site.species.affinity(block) * 0.75
                - index as f32 * 0.21
                - (height + lift - target.y).abs() * 0.38;
            if best.is_some_and(|(previous, _)| score <= previous) {
                continue;
            }
            let mut last = first;
            let fits = (1..=ROUTE_SAMPLES).all(|step| {
                let next = flight.position(flight.period * step as f32 / ROUTE_SAMPLES as f32);
                let clear = airspace(terrain, last, next, site.species, 0.18);
                last = next;
                clear
            });
            if fits {
                best = Some((score, flight));
            }
        }
    }
    best.map(|(_, flight)| flight)
}

struct Seed(u64);

impl Seed {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let a = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let b = (a ^ (a >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((b ^ (b >> 31)) >> 40) as f32 / (1 << 24) as f32
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Flight {
    species: Species,
    center: Vec3,
    radius: Vec2,
    period: f32,
    start: f32,
    direction: f32,
    accent: f32,
    age: f32,
}

impl Flight {
    fn angle(self, age: f32) -> f32 {
        self.start + TAU * age / self.period * self.direction
    }

    fn position(self, age: f32) -> Vec3 {
        let a = self.angle(age);
        let (sin, cos) = a.sin_cos();
        let (rise, sweep) = match self.species {
            Species::Kite => (0.72 * sin + 0.42 * (2.0 * a + self.accent).sin(), sin),
            Species::Moth => (
                0.77 * (2.0 * a).sin() + 0.21 * (5.0 * a + self.accent).sin(),
                sin + 0.19 * (2.0 * a + 0.7).sin(),
            ),
            Species::Ray => (
                0.74 * (a - 0.28).cos() + 0.47 * (2.0 * a + self.accent).sin(),
                sin,
            ),
        };
        self.center + vec3(self.radius.x * cos, rise, self.radius.y * sweep)
    }

    fn pose(self, age: f32) -> Pose {
        let p = self.position(age);
        let before = self.position(age - 0.065);
        let after = self.position(age + 0.065);
        let velocity = (after - before) / 0.13;
        let yaw = velocity.x.atan2(velocity.z);
        let pitch = velocity.y.atan2(horizontal(velocity).length());
        let turn = horizontal(p - before).perp_dot(horizontal(after - p)) / 0.065f32.powi(3);
        let bank = (turn * 0.079).clamp(-0.59, 0.59);
        let climb = (pitch + 0.35).clamp(0.0, 0.9);
        let phase = self.angle(age);
        let (stroke, tip, twist, tail) = match self.species {
            Species::Kite => {
                // A short recovery stroke gives way to a long glide on the downwind arc.
                let power = ((phase + self.accent).cos() + 0.18 + climb).clamp(0.0, 0.95);
                let beat = 1.55 * TAU * age + self.accent;
                (
                    0.15 + 0.45 * power * beat.sin(),
                    -0.07 + 0.34 * power * (beat - 0.80).sin(),
                    -0.05 + 0.18 * climb,
                    0.22 * pitch,
                )
            }
            Species::Moth => {
                let beat = 3.75 * TAU * age + self.accent + 0.45 * (2.0 * phase).sin();
                let effort = 0.57 + 0.22 * climb + 0.08 * (3.0 * phase).sin();
                (
                    0.19 + effort * beat.sin(),
                    0.30 * (beat - 0.74).sin(),
                    0.19 * (beat + 0.55).cos(),
                    -0.21 * pitch + 0.09 * (beat - 1.0).sin(),
                )
            }
            Species::Ray => {
                // The kick travels from the shoulders into the tips and the trailing ribbon.
                let beat = 0.91 * TAU * age + self.accent + 0.32 * (phase + 0.2).sin();
                (
                    0.07 + (0.31 + 0.23 * climb) * beat.sin(),
                    0.48 * (beat - 1.07).sin(),
                    0.17 * (beat - 0.52).cos(),
                    0.29 * (beat - 1.55).sin() + 0.12 * pitch,
                )
            }
        };
        Pose {
            body: Mat4::from_translation(p)
                * Mat4::from_rotation_y(yaw)
                * Mat4::from_rotation_x(-pitch.clamp(-0.60, 0.60))
                * Mat4::from_rotation_z(bank),
            stroke,
            tip,
            twist,
            tail,
            bank,
        }
    }
}

struct Pose {
    body: Mat4,
    stroke: f32,
    tip: f32,
    twist: f32,
    tail: f32,
    bank: f32,
}

#[derive(Default)]
struct Part(Vec<Vertex>);

impl Part {
    fn face(&mut self, [a, b, c]: [Vec3; 3], tint: Color) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        if n == Vec3::ZERO {
            return;
        }
        let light = 0.86 + 0.18 * n.dot(vec3(0.24, 0.87, 0.43));
        let lit = Color::new(
            (tint.r * light).min(1.0),
            (tint.g * light).min(1.0),
            (tint.b * light).min(1.0),
            1.0,
        );
        self.0
            .extend([a, b, c].map(|p| Vertex::new2(p, Vec2::ZERO, lit)));
    }

    fn quad(&mut self, [a, b, c, d]: [Vec3; 4], tint: Color) {
        self.face([a, b, c], tint);
        self.face([a, c, d], tint);
    }

    fn hull(&mut self, rings: &[Ring], colors: [Color; 3]) {
        const OCTAGON: [(f32, f32); 8] = [
            (0.46, 1.0),
            (1.0, 0.46),
            (1.0, -0.46),
            (0.46, -1.0),
            (-0.46, -1.0),
            (-1.0, -0.46),
            (-1.0, 0.46),
            (-0.46, 1.0),
        ];
        for pair in rings.windows(2) {
            let [from, to] = [pair[0], pair[1]]
                .map(|r| OCTAGON.map(|(x, y)| r.center + vec3(x * r.width, y * r.depth, 0.0)));
            for side in 0..8 {
                let next = (side + 1) % 8;
                let paint = match side {
                    7 => colors[0],
                    2..=4 => colors[2],
                    _ => colors[1],
                };
                self.quad([from[side], to[side], to[next], from[next]], paint);
            }
        }
    }

    fn spike(&mut self, start: Vec3, end: Vec3, width: f32, tint: Color) {
        let axis = (end - start).normalize();
        let across = axis
            .cross(if axis.y.abs() > 0.8 { Vec3::X } else { Vec3::Y })
            .normalize()
            * width;
        let up = across.cross(axis);
        let edge = [start + across, start + up, start - across, start - up];
        for i in 0..4 {
            self.face([edge[i], edge[(i + 1) % 4], end], tint);
        }
    }

    fn membrane(&mut self, rows: &[Vein], bands: &[[Color; 3]]) {
        for (pair, &[lead, rear, belly]) in rows.windows(2).zip(bands) {
            let [a, b] = [pair[0], pair[1]];
            self.quad([a.leading, b.leading, b.ridge, a.ridge], lead);
            self.quad([a.ridge, b.ridge, b.trailing, a.trailing], rear);
            self.quad([a.leading, a.keel, b.keel, b.leading], belly);
            self.quad([a.keel, a.trailing, b.trailing, b.keel], belly);
        }
    }

    fn append(&self, frame: &mut Vec<Vertex>, transform: Mat4) {
        frame.extend(self.0.iter().map(|vertex| Vertex {
            position: transform.transform_point3(vertex.position),
            ..*vertex
        }));
    }
}

#[derive(Clone, Copy)]
struct Ring {
    center: Vec3,
    width: f32,
    depth: f32,
}

fn ring(y: f32, z: f32, width: f32, depth: f32) -> Ring {
    Ring {
        center: vec3(0.0, y, z),
        width,
        depth,
    }
}

#[derive(Clone, Copy)]
struct Vein {
    leading: Vec3,
    ridge: Vec3,
    trailing: Vec3,
    keel: Vec3,
}

fn vein(x: f32, y: f32, lead: f32, ridge: f32, trail: f32, thickness: f32) -> Vein {
    Vein {
        leading: vec3(x, y, lead),
        ridge: vec3(x, y + thickness, ridge),
        trailing: vec3(x, y, trail),
        keel: vec3(x, y - thickness, ridge),
    }
}

#[derive(Default)]
struct Rig {
    body: Part,
    wing: Part,
    tip: Part,
    tail: Part,
    tail_tip: Part,
    wing_root: Vec3,
    wing_joint: Vec3,
    tail_root: Vec3,
    tail_joint: Vec3,
}

impl Rig {
    fn vertex_count(&self) -> usize {
        self.body.0.len()
            + 2 * (self.wing.0.len() + self.tip.0.len())
            + self.tail.0.len()
            + self.tail_tip.0.len()
    }

    fn assemble(&self, frame: &mut Vec<Vertex>, pose: Pose) {
        self.body.append(frame, pose.body);
        for side in [-1.0, 1.0] {
            let mirror = Mat4::from_scale(vec3(side, 1.0, 1.0));
            let wing = pose.body
                * mirror
                * Mat4::from_translation(self.wing_root)
                * Mat4::from_rotation_z(pose.stroke - 0.23 * side * pose.bank)
                * Mat4::from_rotation_y(pose.twist + 0.19 * side * pose.bank);
            self.wing.append(frame, wing);
            let tip =
                wing * Mat4::from_translation(self.wing_joint) * Mat4::from_rotation_z(pose.tip);
            self.tip.append(frame, tip);
        }
        let tail = pose.body
            * Mat4::from_translation(self.tail_root)
            * Mat4::from_rotation_x(pose.tail)
            * Mat4::from_rotation_y(0.38 * pose.bank);
        self.tail.append(frame, tail);
        self.tail_tip.append(
            frame,
            tail * Mat4::from_translation(self.tail_joint)
                * Mat4::from_rotation_x(0.77 * pose.tail)
                * Mat4::from_rotation_y(0.23 * pose.bank),
        );
    }
}

fn swatch(rgb: u32) -> Color {
    color_u8!(rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff, 255)
}

fn eyes(body: &mut Part, at: Vec3, size: f32, iris: Color) {
    for side in [-1.0, 1.0] {
        let eye = vec3(side * at.x, at.y, at.z);
        body.spike(
            eye - Vec3::Z * size * 0.62,
            eye + vec3(side * size * 0.30, 0.0, size),
            size,
            iris,
        );
    }
}

fn marsh_kite() -> Rig {
    let copper = swatch(0xe47e42);
    let sienna = swatch(0xa34b2b);
    let cream = swatch(0xffdb9c);
    let teal = swatch(0x1bbcae);
    let deep = swatch(0x166374);
    let lagoon = swatch(0x85e2ca);
    let ink = swatch(0x213b43);
    let mut rig = Rig {
        wing_root: vec3(0.25, 0.025, 0.0),
        wing_joint: vec3(0.89, 0.09, 0.0),
        tail_root: vec3(0.0, -0.03, -0.62),
        ..Rig::default()
    };
    rig.body.hull(
        &[
            ring(0.00, -0.94, 0.0, 0.0),
            ring(0.00, -0.47, 0.21, 0.17),
            ring(0.00, 0.18, 0.28, 0.24),
            ring(0.10, 0.52, 0.19, 0.19),
        ],
        [copper, sienna, cream],
    );
    rig.body.hull(
        &[
            ring(0.10, 0.52, 0.19, 0.19),
            ring(0.08, 0.74, 0.13, 0.13),
            ring(0.015, 0.99, 0.0, 0.0),
        ],
        [cream, copper, ink],
    );
    eyes(&mut rig.body, vec3(0.155, 0.16, 0.64), 0.064, ink);
    for side in [-1.0, 1.0] {
        rig.body.spike(
            vec3(0.12 * side, -0.15, -0.15),
            vec3(0.17 * side, -0.31, -0.38),
            0.065,
            sienna,
        );
    }

    rig.wing.membrane(
        &[
            vein(-0.13, 0.00, 0.31, 0.00, -0.52, 0.09),
            vein(0.46, 0.026, 0.45, 0.04, -0.66, 0.10),
            vein(0.89, 0.09, 0.28, -0.06, -0.61, 0.0),
        ],
        &[[copper, teal, sienna], [lagoon, teal, teal]],
    );
    rig.tip.membrane(
        &[
            vein(0.00, 0.00, 0.28, -0.06, -0.61, 0.0),
            vein(0.33, -0.025, 0.21, -0.14, -0.82, 0.04),
            vein(0.53, -0.030, 0.10, -0.19, -0.56, 0.035),
            vein(0.73, -0.066, -0.04, -0.29, -0.75, 0.02),
            vein(1.02, -0.095, -0.43, -0.43, -0.43, 0.0),
        ],
        &[
            [lagoon, teal, lagoon],
            [teal, deep, teal],
            [deep, teal, deep],
            [teal, ink, deep],
        ],
    );
    rig.tail.membrane(
        &[
            vein(-0.59, 0.07, -0.99, -0.99, -0.99, 0.0),
            vein(-0.27, 0.025, -0.34, -0.58, -0.88, 0.018),
            vein(0.00, 0.00, 0.11, -0.15, -0.41, 0.045),
            vein(0.27, 0.025, -0.34, -0.58, -0.88, 0.018),
            vein(0.59, 0.07, -0.99, -0.99, -0.99, 0.0),
        ],
        &[
            [teal, deep, deep],
            [copper, teal, lagoon],
            [copper, teal, lagoon],
            [teal, deep, deep],
        ],
    );
    rig
}

fn cinder_moth() -> Rig {
    let coal = swatch(0x3e2436);
    let wine = swatch(0x88405c);
    let kiln = swatch(0xe9543f);
    let ember = swatch(0xff8a46);
    let pollen = swatch(0xffd17d);
    let coral = swatch(0xffaa80);
    let shell = swatch(0xb8674d);
    let mut rig = Rig {
        wing_root: vec3(0.22, 0.07, 0.02),
        wing_joint: vec3(0.73, 0.045, 0.0),
        tail_root: vec3(0.0, -0.015, -0.27),
        ..Rig::default()
    };
    rig.body.hull(
        &[
            ring(0.00, -0.47, 0.0, 0.0),
            ring(0.00, -0.19, 0.27, 0.26),
            ring(0.02, 0.22, 0.31, 0.28),
            ring(0.045, 0.43, 0.23, 0.23),
        ],
        [ember, wine, shell],
    );
    rig.body.hull(
        &[
            ring(0.045, 0.43, 0.23, 0.23),
            ring(0.05, 0.58, 0.18, 0.17),
            ring(0.035, 0.72, 0.0, 0.0),
        ],
        [pollen, coral, wine],
    );
    eyes(&mut rig.body, vec3(0.17, 0.085, 0.54), 0.093, coal);
    for side in [-1.0, 1.0] {
        let t = |x: f32, y, z| vec3(x * side, y, z);
        let elbow = t(0.32, 0.34, 0.86);
        rig.body
            .spike(t(0.12, 0.19, 0.48), t(0.35, 0.37, 0.92), 0.066, pollen);
        rig.body.spike(elbow, t(0.57, 0.41, 1.06), 0.053, ember);
        rig.body.spike(elbow, t(0.36, 0.52, 1.04), 0.044, pollen);
        for z in [-0.19, 0.10, 0.29] {
            rig.body
                .spike(t(0.13, -0.12, z), t(0.29, -0.34, z - 0.15), 0.050, shell);
        }
    }

    // Separate hindwings leave a notch behind each lantern-colored forewing.
    rig.wing.membrane(
        &[
            vein(-0.13, 0.00, 0.30, 0.08, -0.31, 0.08),
            vein(0.37, 0.04, 0.70, 0.21, -0.28, 0.11),
            vein(0.73, 0.045, 0.84, 0.16, -0.21, 0.0),
        ],
        &[[coal, kiln, wine], [pollen, ember, ember]],
    );
    rig.wing.membrane(
        &[
            vein(-0.13, -0.025, 0.04, -0.31, -0.58, 0.065),
            vein(0.22, -0.085, -0.12, -0.52, -0.96, 0.10),
            vein(0.56, -0.135, -0.39, -0.67, -1.04, 0.055),
            vein(0.84, -0.16, -0.60, -0.71, -0.88, 0.029),
            vein(0.98, -0.20, -0.69, -0.69, -0.69, 0.0),
        ],
        &[
            [kiln, wine, kiln],
            [coral, kiln, coral],
            [ember, wine, kiln],
            [kiln, coal, wine],
        ],
    );
    rig.tip.membrane(
        &[
            vein(0.00, 0.00, 0.84, 0.16, -0.21, 0.0),
            vein(0.35, -0.01, 0.76, 0.22, -0.14, 0.078),
            vein(0.58, -0.045, 0.57, 0.22, 0.04, 0.045),
            vein(0.70, -0.08, 0.45, 0.45, 0.45, 0.0),
        ],
        &[
            [pollen, kiln, pollen],
            [ember, wine, ember],
            [kiln, coal, wine],
        ],
    );
    rig.tail.hull(
        &[
            ring(-0.14, -0.82, 0.0, 0.0),
            ring(-0.08, -0.63, 0.12, 0.11),
            ring(-0.05, -0.48, 0.17, 0.14),
        ],
        [ember, wine, coal],
    );
    rig.tail.hull(
        &[
            ring(-0.05, -0.48, 0.17, 0.14),
            ring(-0.02, -0.27, 0.20, 0.16),
            ring(0.00, 0.06, 0.19, 0.16),
        ],
        [pollen, kiln, coral],
    );
    rig
}

fn veil_ray() -> Rig {
    let indigo = swatch(0x323d78);
    let marine = swatch(0x37699d);
    let violet = swatch(0x8c86d6);
    let blue = swatch(0x617fc9);
    let frost = swatch(0xc9f0fd);
    let mint = swatch(0x72d9df);
    let periwinkle = swatch(0xaeb6f2);
    let mut rig = Rig {
        wing_root: vec3(0.37, 0.0, -0.02),
        wing_joint: vec3(1.17, 0.11, 0.0),
        tail_root: vec3(0.0, -0.015, -0.89),
        tail_joint: vec3(0.0, -0.11, -0.88),
        ..Rig::default()
    };
    rig.body.hull(
        &[
            ring(0.00, -1.15, 0.0, 0.0),
            ring(0.00, -0.67, 0.35, 0.18),
            ring(0.025, 0.17, 0.54, 0.27),
            ring(0.00, 0.63, 0.42, 0.19),
            ring(-0.02, 0.91, 0.28, 0.105),
            ring(-0.04, 1.06, 0.0, 0.0),
        ],
        [periwinkle, indigo, frost],
    );
    eyes(&mut rig.body, vec3(0.32, -0.02, 0.81), 0.087, mint);
    for side in [-1.0, 1.0] {
        rig.body.spike(
            vec3(0.30 * side, -0.045, 0.63),
            vec3(0.44 * side, 0.07, 1.03),
            0.105,
            violet,
        );
    }

    rig.wing.membrane(
        &[
            vein(-0.19, 0.00, 0.56, -0.09, -0.79, 0.15),
            vein(0.42, 0.02, 0.49, -0.04, -1.03, 0.16),
            vein(0.84, 0.065, 0.23, -0.24, -0.93, 0.11),
            vein(1.17, 0.11, 0.05, -0.38, -0.90, 0.0),
        ],
        &[
            [indigo, marine, frost],
            [blue, violet, periwinkle],
            [mint, marine, mint],
        ],
    );
    rig.tip.membrane(
        &[
            vein(0.00, 0.00, 0.05, -0.38, -0.90, 0.0),
            vein(0.46, 0.035, -0.22, -0.51, -0.88, 0.067),
            vein(0.87, 0.13, -0.51, -0.69, -0.93, 0.036),
            vein(1.16, 0.25, -0.80, -0.80, -0.80, 0.0),
        ],
        &[
            [blue, violet, periwinkle],
            [violet, indigo, marine],
            [frost, mint, frost],
        ],
    );
    rig.tail.hull(
        &[
            ring(-0.11, -0.88, 0.108, 0.035),
            ring(-0.22, -0.48, 0.14, 0.054),
            ring(-0.04, 0.09, 0.20, 0.077),
        ],
        [mint, blue, periwinkle],
    );
    rig.tail_tip.hull(
        &[
            ring(0.04, -0.91, 0.0, 0.0),
            ring(0.16, -0.62, 0.11, 0.037),
            ring(0.12, -0.33, 0.15, 0.032),
            ring(0.00, 0.00, 0.108, 0.035),
        ],
        [frost, violet, mint],
    );
    rig
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrival(seed: u64, realm: Realm) -> (Terrain, Vec3) {
        let mut terrain = Terrain::new(seed, realm);
        for x in -2..=2 {
            for z in -2..=2 {
                terrain.prepare([x, z]);
            }
        }
        let feet =
            Vec3::from_array(world::spawn(seed, realm).map(|p| p as f32)) + vec3(0.5, 0.0, 0.5);
        (terrain, feet)
    }

    #[test]
    fn seeded_arrivals_put_a_flock_in_the_vista() {
        for realm in Realm::ALL {
            for seed in [0, 1, 42, 67_309, 3_982_131_897, u64::MAX] {
                let (terrain, feet) = arrival(seed, realm);
                let mut a = Fauna::new();
                let mut b = Fauna::new();
                a.tick(0.0, feet, &terrain);
                b.tick(8.0, feet, &terrain);
                assert_eq!(a.slots, b.slots, "{seed} {realm:?}");
                assert_eq!(a.slots.iter().flatten().count(), FLOCK, "{seed} {realm:?}");
                let eye = feet + Vec3::Y * EYE_HEIGHT;
                for frame in 0..36 {
                    let time = frame as f32 * 0.33;
                    let seen = a
                        .slots
                        .iter()
                        .flatten()
                        .filter(|flight| {
                            let p = flight.position(time);
                            let delta = p - eye;
                            (10.0..=30.0).contains(&delta.length())
                                && delta.z > 0.0
                                && delta.x.abs() < delta.z * 0.95
                                && (delta.y + 0.07 * delta.z).abs() < delta.z * 0.55
                                && line_of_sight(&terrain, eye, p)
                        })
                        .count();
                    assert!(seen >= 2, "{seed} {realm:?} at {time:.2}s: {seen}");
                }
            }
        }
    }

    #[test]
    fn changing_terrain_discards_unloaded_routes_and_reseeds() {
        let (mut terrain, feet) = arrival(42, Realm::Lowlands);
        let mut fauna = Fauna::new();
        fauna.tick(0.0, feet, &terrain);
        let original = fauna.slots;
        assert!(original[0].is_some());

        terrain.chunks.clear();
        fauna.tick(0.12, feet, &terrain);
        assert_eq!(fauna.slots, [None; FLOCK]);
        let (terrain, feet) = arrival(43, Realm::Lowlands);
        fauna.tick(0.24, feet, &terrain);
        assert!(fauna.slots[0].is_some());
        assert_ne!(fauna.slots, original);

        let (terrain, feet) = arrival(43, Realm::Skyreach);
        fauna.tick(0.36, feet, &terrain);
        assert_eq!(fauna.site.unwrap().species, Species::Ray);
        fauna.clear();
        assert!(fauna.site.is_none());
        assert_eq!(fauna.slots, [None; FLOCK]);
    }

    #[test]
    fn terrain_edits_close_a_flight_lane() {
        use crate::player::Hit;
        use crate::session::Expedition;

        let (terrain, feet) = arrival(42, Realm::Lowlands);
        let mut game = Expedition::new(42);
        game.terrain = terrain;
        let mut fauna = Fauna::new();
        fauna.tick(0.0, feet, &game.terrain);
        let original = fauna.slots[0].unwrap();
        let blocked = voxel(original.position(0.12 + LOOK_AHEAD));
        let hit = Hit {
            block: blocked,
            adjacent: blocked,
            distance: 0.0,
        };
        assert!(game.build(hit).unwrap().solid());

        fauna.tick(0.12, feet, &game.terrain);
        assert!(fauna.slots[0].is_none());
        for step in 2..=6 {
            fauna.tick(step as f32 * 0.12, feet, &game.terrain);
        }
        let rerouted = fauna.slots[0].unwrap();
        assert_ne!(original.center, rerouted.center);
    }

    #[test]
    fn articulated_meshes_fit_inside_their_clearance_envelopes() {
        let fauna = Fauna::new();
        let mut vertices = Vec::new();
        for realm in Realm::ALL {
            let (terrain, feet) = arrival(67_309, realm);
            let site = Site::arrival_near(feet, &terrain).unwrap();
            let rig = &fauna.rigs[site.species as usize];
            assert!(rig.vertex_count() * FLOCK <= fauna.frame.borrow().vertices.capacity());
            assert!(rig.vertex_count() * FLOCK < u16::MAX as usize);
            for index in 0..FLOCK {
                let flight = survey(&terrain, site, index).unwrap();
                for step in 0..240 {
                    let age = step as f32 * 0.052;
                    let center = flight.position(age);
                    vertices.clear();
                    rig.assemble(&mut vertices, flight.pose(age));
                    assert_eq!(vertices.len(), rig.vertex_count());
                    for triangle in vertices.as_chunks::<3>().0 {
                        let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(|v| v.position);
                        assert!((b - a).cross(c - a).length_squared() > 0.0);
                        for point in [a, b, c] {
                            let extent = (point - center).abs();
                            assert!(
                                extent.cmple(site.species.clearance()).all(),
                                "{realm:?} at {age:.2}s: {extent:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
