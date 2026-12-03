use std::cell::RefCell;
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

use macroquad::prelude::*;

use crate::art::Atlas;
use crate::workshop::{Facing, Machine, MachineKind};
use crate::world::{Block, Pos};

const ROLLER_FACETS: usize = 8;
const ROLLER_CENTERS: [f32; 3] = [-0.286, 0.0, 0.286];
const RUNWAY_QUADS: usize = 2 * (6 + 2) + ROLLER_CENTERS.len() * ROLLER_FACETS;
// Rails and rollers, with room for a departing item, a cache pull, and standing stock.
const MAX_QUADS: usize = RUNWAY_QUADS + 3 * 6;
const QUAD_INDICES: [u16; MAX_QUADS * 6] = quad_indices();
const CARGO_DECK: f32 = 1.089;
const CARGO_RECESSED: f32 = 0.795;
const CARGO_FORWARD: Vec3 = Vec3::new(FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2);

thread_local! {
    static VERTICES: RefCell<Vec<Vertex>> = RefCell::new(Vec::with_capacity(MAX_QUADS * 4));
}

/// Submit Workshop details to the active world camera, after the solid terrain.
pub fn draw(pos: Pos, machine: &Machine, time: f32, phase: f32, atlas: &Atlas, ambient: Vec3) {
    let variation = pos[0].rem_euclid(17) as f32 * 0.67 + pos[2].rem_euclid(13) as f32 * 0.43;

    VERTICES.with_borrow_mut(|vertices| {
        vertices.clear();
        let mut detail = Detail::at_fixture(vertices, pos, machine.facing, ambient);
        match machine.kind {
            MachineKind::Runway => runway(&mut detail, machine, time + variation),
            MachineKind::Kiln => kiln(&mut detail, machine, time + variation),
        }
        cargoes(&mut detail, machine, phase.clamp(0.0, 1.0));
        let index_count = vertices.len() / 4 * 6;
        // Macroquad copies these slices into its batch. All the quads share the atlas
        // and use the world's depth test, including the small sparks.
        let context = unsafe { get_internal_gl() };
        context.quad_gl.texture(Some(&atlas.texture));
        context.quad_gl.draw_mode(DrawMode::Triangles);
        context
            .quad_gl
            .geometry(vertices, &QUAD_INDICES[..index_count]);
    });
}

fn runway(detail: &mut Detail<'_>, machine: &Machine, time: f32) {
    let copper = color_u8!(158, 95, 61, 255);
    let glint = color_u8!(223, 161, 98, 255);
    let enamel = color_u8!(107, 154, 134, 255);
    for (left, right) in [(-0.418, -0.293), (0.293, 0.418)] {
        let middle = (left + right) * 0.5;
        detail.cuboid(
            vec3(left, 0.997, -0.474),
            vec3(right, 1.068, 0.474),
            copper,
            None,
        );
        detail.flat(
            [
                vec3(left + 0.016, 1.071, -0.432),
                vec3(left + 0.016, 1.071, 0.432),
                vec3(left + 0.043, 1.071, 0.432),
                vec3(left + 0.043, 1.071, -0.432),
            ],
            glint,
        );
        detail.flat(
            [
                vec3(middle, 1.074, 0.349),
                vec3(middle + 0.046, 1.074, 0.154),
                vec3(middle, 1.074, 0.195),
                vec3(middle - 0.046, 1.074, 0.154),
            ],
            enamel,
        );
    }

    let moving = machine.throughput();
    let angle = if moving { time * 8.5 } else { 0.3 };
    let ring: [(f32, f32); ROLLER_FACETS] = std::array::from_fn(|i| {
        let (sine, cosine) = (angle + i as f32 * TAU / ROLLER_FACETS as f32).sin_cos();
        (1.049 + cosine * 0.044, sine * 0.044)
    });
    for i in 0..ROLLER_FACETS {
        let (y0, z0) = ring[i];
        let (y1, z1) = ring[(i + 1) % ROLLER_FACETS];
        let metal = match i {
            0 => color_u8!(191, 131, 77, 255),
            4 => color_u8!(117, 153, 138, 255),
            _ => color_u8!(83, 106, 106, 255),
        };
        let light = 0.56 + 0.44 * ((y0 + y1 - 2.098) / 0.088).max(0.0);
        for z in ROLLER_CENTERS {
            detail.flat(
                [
                    vec3(-0.303, y0, z + z0),
                    vec3(-0.303, y1, z + z1),
                    vec3(0.303, y1, z + z1),
                    vec3(0.303, y0, z + z0),
                ],
                shade(metal, light),
            );
        }
    }
}

fn cargoes(detail: &mut Detail<'_>, machine: &Machine, phase: f32) {
    let on_runway = machine.kind == MachineKind::Runway;
    let send = machine.sent_cargo();
    // At the start of departure the moving piece already covers the standing pose.
    if on_runway
        && (phase > 0.0 || send.is_none())
        && let Some(block) = machine.queued_cargo()
    {
        detail.cargo(Vec3::Y * CARGO_DECK, block);
    }
    // The sender draws all of a machine send, including across the recipient's edge.
    if let Some(send) = send {
        let to = direction(send.facing);
        let base = cargo_path(Vec3::ZERO, to, on_runway, send.to_runway, phase);
        detail.cargo(base, send.block);
    }
    // A cache has no workshop detail pass, so the receiving machine draws its pull.
    if let Some((block, facing)) = machine.pulled_cargo() {
        let from = -direction(facing);
        let base = cargo_path(from, Vec3::ZERO, false, on_runway, phase);
        detail.cargo(base, block);
    }
}

fn direction(facing: Facing) -> Vec3 {
    Vec3::from_array(facing.offset().map(|n| n as f32))
}

fn cargo_path(from: Vec3, to: Vec3, from_runway: bool, to_runway: bool, phase: f32) -> Vec3 {
    // Enter or leave enclosed fixtures well within their footprint. Both sides
    // of the seam stay above the fixture tops at full standing scale.
    let recess = |progress: f32| {
        let t = (1.0 - 3.0 * progress).max(0.0);
        (CARGO_DECK - CARGO_RECESSED) * t * t * (3.0 - 2.0 * t)
    };
    let rise = if from_runway { 0.0 } else { recess(phase) };
    let drop = if to_runway { 0.0 } else { recess(1.0 - phase) };
    let arc = 4.0 * phase * (1.0 - phase);
    // A small lift keeps the moving top face clear of standing stock at pickup/arrival.
    let height = CARGO_DECK - rise - drop + 0.018 * arc * arc;
    from.lerp(to, phase) + Vec3::Y * height
}

fn kiln(detail: &mut Detail<'_>, machine: &Machine, time: f32) {
    let active = machine.active();
    let breathe = if active {
        0.74 + 0.13 * (time * 9.0).sin() + 0.12 * machine.progress()
    } else {
        0.0
    };
    let outer = [
        (-0.328, 0.199),
        (0.328, 0.199),
        (0.328, 0.662),
        (0.216, 0.819),
        (-0.216, 0.819),
        (-0.328, 0.662),
    ];
    let inner = [
        (-0.251, 0.266),
        (0.251, 0.266),
        (0.251, 0.633),
        (0.171, 0.747),
        (-0.171, 0.747),
        (-0.251, 0.633),
    ];
    let outer = outer.map(|(x, y)| door(x, y, 0.005));
    let inner = inner.map(|(x, y)| door(x, y, 0.017));
    let frame = color_u8!(138, 104, 79, 255);
    let lit_frame = color_u8!(205, 126, 67, 255);
    let bevels = [0.79, 0.66, 0.91, 1.20, 1.04, 0.84];
    for (i, bevel) in bevels.into_iter().enumerate() {
        let next = (i + 1) % outer.len();
        let warm = if i == 0 { 0.75 } else { 0.28 };
        let rim = shade(tint(frame, lit_frame, breathe * warm), bevel);
        detail.gradient(
            [outer[i], outer[next], inner[next], inner[i]],
            [shade(rim, 0.73), shade(rim, 0.73), rim, rim],
        );
    }
    let coal = tint(
        color_u8!(39, 38, 42, 255),
        color_u8!(255, 170, 82, 255),
        breathe,
    );
    let flame = tint(
        color_u8!(26, 30, 36, 255),
        color_u8!(191, 61, 40, 255),
        breathe,
    );
    let soot = color_u8!(24, 26, 31, 255);
    for (corners, low, high) in [
        ([inner[0], inner[1], inner[2], inner[5]], coal, flame),
        ([inner[5], inner[2], inner[3], inner[4]], flame, soot),
    ] {
        detail.gradient(corners, [low, low, high, high]);
    }

    // Thin draft vanes tilt about their horizontal axles as the kiln breathes.
    let tilt = if active {
        0.42 + 0.63 * (time * 4.1).sin()
    } else {
        0.22
    };
    let (pitch, height) = tilt.sin_cos();
    for y in [0.333, 0.411, 0.489, 0.567] {
        let lower = y - height * 0.021;
        let upper = y + height * 0.021;
        let near = 0.038 + pitch * 0.014;
        let far = 0.038 - pitch * 0.014;
        let metal = tint(
            color_u8!(57, 55, 55, 255),
            color_u8!(124, 69, 45, 255),
            breathe,
        );
        detail.gradient(
            [
                door(-0.251, lower, near),
                door(0.251, lower, near),
                door(0.251, upper, far),
                door(-0.251, upper, far),
            ],
            [shade(metal, 0.57), shade(metal, 0.57), metal, metal],
        );
    }
    if active {
        let previous = detail.ambient;
        detail.ambient = detail.ambient.lerp(Vec3::ONE, 0.79);
        // Heat shows in the cap vents even when another machine covers the door.
        let vent = tint(
            color_u8!(110, 53, 38, 255),
            color_u8!(238, 146, 70, 255),
            breathe,
        );
        for (x, z) in [(0.0, -0.297), (0.297, 0.0), (0.0, 0.297), (-0.297, 0.0)] {
            detail.flat(
                [
                    vec3(x - 0.026, 1.006, z),
                    vec3(x, 1.006, z + 0.021),
                    vec3(x + 0.026, 1.006, z),
                    vec3(x, 1.006, z - 0.021),
                ],
                vent,
            );
        }
        for (x, offset) in [(-0.121, 0.0), (0.105, 0.56)] {
            let rise = (time * 1.21 + offset).rem_euclid(1.0);
            let x = x + 0.04 * (rise * 5.0 + offset).sin();
            let y = 0.320 + rise * 0.405;
            let size = 0.018 * (1.0 - (2.0 * rise - 1.0).abs());
            detail.flat(
                [
                    door(x - size, y, 0.054),
                    door(x, y - size, 0.054),
                    door(x + size, y, 0.054),
                    door(x, y + size * 1.52, 0.054),
                ],
                tint(
                    color_u8!(223, 97, 44, 255),
                    color_u8!(255, 222, 133, 255),
                    1.0 - rise,
                ),
            );
        }
        detail.ambient = previous;
    }
}

fn door(x: f32, y: f32, depth: f32) -> Vec3 {
    vec3(x, y, 0.5 + depth)
}

struct Detail<'a> {
    vertices: &'a mut Vec<Vertex>,
    origin: Vec3,
    forward: Vec3,
    right: Vec3,
    ambient: Vec3,
}

impl<'a> Detail<'a> {
    fn at_fixture(vertices: &'a mut Vec<Vertex>, pos: Pos, facing: Facing, ambient: Vec3) -> Self {
        let forward = direction(facing);
        Self {
            vertices,
            origin: Vec3::from_array(pos.map(|n| n as f32)) + vec3(0.5, 0.0, 0.5),
            forward,
            right: Vec3::Y.cross(forward),
            ambient,
        }
    }

    fn cargo(&mut self, base: Vec3, block: Block) {
        // Keep the cargo in the same world orientation when it turns onto another runway.
        let mut cargo = Detail {
            vertices: self.vertices,
            origin: self.origin + base,
            forward: CARGO_FORWARD,
            right: Vec3::Y.cross(CARGO_FORWARD),
            ambient: self.ambient,
        };
        cargo.cuboid(
            vec3(-0.108, 0.0, -0.103),
            vec3(0.108, 0.169, 0.103),
            WHITE,
            Some(block),
        );
    }

    fn quad(&mut self, corners: [Vec3; 4], uvs: [Vec2; 4], colors: [Color; 4]) {
        for i in 0..4 {
            let p = corners[i];
            let world = self.origin + self.right * p.x + Vec3::Y * p.y + self.forward * p.z;
            self.vertices.push(Vertex::new2(
                world,
                uvs[i],
                crate::render::tint(colors[i], self.ambient),
            ));
        }
    }

    fn flat(&mut self, corners: [Vec3; 4], color: Color) {
        self.gradient(corners, [color; 4]);
    }

    fn gradient(&mut self, corners: [Vec3; 4], colors: [Color; 4]) {
        self.quad(corners, [Atlas::solid_uv(); 4], colors);
    }

    fn cuboid(&mut self, low: Vec3, high: Vec3, color: Color, block: Option<Block>) {
        let [x, y, z] = low.to_array();
        let [r, t, f] = high.to_array();
        let points = [
            vec3(x, y, z),
            vec3(r, y, z),
            vec3(r, y, f),
            vec3(x, y, f),
            vec3(x, t, z),
            vec3(r, t, z),
            vec3(r, t, f),
            vec3(x, t, f),
        ];
        let faces = [
            ([4, 7, 6, 5], 1, 1.0),
            ([3, 0, 1, 2], -1, 0.56),
            ([7, 3, 2, 6], 0, 0.84),
            ([5, 1, 0, 4], 0, 0.69),
            ([6, 2, 1, 5], 0, 0.77),
            ([4, 0, 3, 7], 0, 0.63),
        ];
        for (order, y, light) in faces {
            let uv = block.map_or([Atlas::solid_uv(); 4], |block| {
                Atlas::face_uv(block, [0, y, 0])
            });
            self.quad(
                order.map(|i| points[i]),
                [uv[0], uv[3], uv[2], uv[1]],
                [shade(color, light); 4],
            );
        }
    }
}

fn shade(color: Color, light: f32) -> Color {
    Color::new(
        (color.r * light).min(1.0),
        (color.g * light).min(1.0),
        (color.b * light).min(1.0),
        color.a,
    )
}

fn tint(from: Color, to: Color, amount: f32) -> Color {
    Color::new(
        from.r + (to.r - from.r) * amount,
        from.g + (to.g - from.g) * amount,
        from.b + (to.b - from.b) * amount,
        1.0,
    )
}

const fn quad_indices() -> [u16; MAX_QUADS * 6] {
    let mut indices = [0; MAX_QUADS * 6];
    let mut i = 0;
    while i < MAX_QUADS {
        let v = (i * 4) as u16;
        let j = i * 6;
        indices[j] = v;
        indices[j + 1] = v + 1;
        indices[j + 2] = v + 2;
        indices[j + 3] = v;
        indices[j + 4] = v + 2;
        indices[j + 5] = v + 3;
        i += 1;
    }
    indices
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use super::*;
    use crate::inventory::{Inventory, Stack};
    use crate::storage::Cache;
    use crate::workshop::{Slot, pulse};
    use crate::world::Realm;

    const ORIGIN: Pos = [0, 0, 0];
    const REALM: Realm = Realm::Lowlands;
    const EPSILON: f32 = 0.00001;

    fn detail(vertices: &mut Vec<Vertex>, pos: Pos, facing: Facing) -> Detail<'_> {
        Detail::at_fixture(vertices, pos, facing, Vec3::ONE)
    }

    fn stock(count: u16) -> Stack {
        Stack {
            block: Block::Stone,
            count,
        }
    }

    fn stocked_runway(facing: Facing, count: u16) -> Machine {
        let mut machine = Machine::new(MachineKind::Runway, facing);
        let mut kit = Inventory::default();
        kit.cursor = Some(stock(count));
        machine.click(Slot::Output, &mut kit, false);
        machine
    }

    #[test]
    fn cargo_geometry_keeps_standing_scale_across_every_seam() {
        let mut standing = Vec::new();
        detail(&mut standing, ORIGIN, Facing::North).cargo(Vec3::Y * CARGO_DECK, Block::Stone);
        assert_eq!(standing.len(), 24);

        let mut moving = Vec::new();
        for facing in Facing::ALL {
            let step = direction(facing);
            for (from_runway, to_runway) in
                [(true, true), (true, false), (false, true), (false, false)]
            {
                for phase in [0.0, 0.35, 0.49, 0.5, 0.51, 0.65, 1.0] {
                    moving.clear();
                    let base = cargo_path(Vec3::ZERO, step, from_runway, to_runway, phase);
                    detail(&mut moving, ORIGIN, facing).cargo(base, Block::Stone);
                    assert_eq!(moving.len(), standing.len());
                    for (live, rest) in moving.iter().zip(&standing) {
                        let relative = live.position - rest.position;
                        assert!(relative.abs_diff_eq(base - Vec3::Y * CARGO_DECK, EPSILON));
                        assert_eq!(live.uv, rest.uv);
                    }
                    if (0.35..=0.65).contains(&phase) {
                        assert!(moving.iter().all(|v| v.position.y >= CARGO_DECK));
                    }
                    if phase == 0.5 {
                        let along = |v: &Vertex| (v.position - vec3(0.5, 0.0, 0.5)).dot(step);
                        assert!(moving.iter().any(|v| along(v) < 0.5));
                        assert!(moving.iter().any(|v| along(v) > 0.5));
                    }
                }
                let start = cargo_path(Vec3::ZERO, step, from_runway, to_runway, 0.0);
                let end = cargo_path(Vec3::ZERO, step, from_runway, to_runway, 1.0);
                for (grounded, base) in [(from_runway, start), (to_runway, end)] {
                    if grounded {
                        assert_eq!(base.y, CARGO_DECK);
                    } else {
                        assert!(base.y + 0.169 < 1.0);
                    }
                }
            }
        }
    }

    #[test]
    fn cargo_geometry_joins_side_fed_arrival_to_next_pulse_departure() {
        let bend = [0, 0, 1];
        let sink = [-1, 0, 1];
        let mut cells = BTreeMap::from([
            (ORIGIN, stocked_runway(Facing::North, 1)),
            (bend, Machine::new(MachineKind::Runway, Facing::East)),
        ]);
        let mut caches = HashMap::from([((REALM, sink), Cache::default())]);
        let mut arrival = Vec::new();
        let mut departure = Vec::new();

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&ORIGIN].empty());
        cargoes(
            &mut detail(&mut arrival, ORIGIN, Facing::North),
            &cells[&ORIGIN],
            1.0,
        );
        cargoes(
            &mut detail(&mut arrival, bend, Facing::East),
            &cells[&bend],
            1.0,
        );
        assert_eq!(arrival.len(), 24);

        assert!(pulse(REALM, &mut cells, &mut caches));
        assert!(cells[&bend].empty());
        cargoes(
            &mut detail(&mut departure, bend, Facing::East),
            &cells[&bend],
            0.0,
        );
        assert_eq!(departure.len(), arrival.len());
        for (arrived, departing) in arrival.iter().zip(&departure) {
            assert!(arrived.position.abs_diff_eq(departing.position, EPSILON));
            assert_eq!(arrived.uv, departing.uv);
            assert_eq!(arrived.color, departing.color);
        }
    }

    #[test]
    fn cargo_geometry_fits_queued_stock_and_two_transfers_in_one_fixture() {
        let rear = [0, 0, -1];
        let front = [0, 0, 1];
        let mut cells = BTreeMap::from([(ORIGIN, stocked_runway(Facing::North, 2))]);
        let mut source = Cache::default();
        source.slots[0] = Some(stock(1));
        let mut caches =
            HashMap::from([((REALM, rear), source), ((REALM, front), Cache::default())]);
        assert!(pulse(REALM, &mut cells, &mut caches));
        let machine = &cells[&ORIGIN];
        let mut vertices = Vec::with_capacity(MAX_QUADS * 4);
        let mut fixture = detail(&mut vertices, ORIGIN, Facing::North);
        runway(&mut fixture, machine, 0.0);
        cargoes(&mut fixture, machine, 0.5);
        assert_eq!(vertices.len(), MAX_QUADS * 4);
        assert_eq!(
            usize::from(*QUAD_INDICES.iter().max().unwrap()) + 1,
            vertices.len()
        );
    }
}
