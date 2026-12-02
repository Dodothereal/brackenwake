use std::cell::RefCell;
use std::f32::consts::TAU;

use macroquad::prelude::*;

use crate::art::Atlas;
use crate::workshop::{Machine, MachineKind, Slot};
use crate::world::{Block, Pos};

const ROLLER_FACETS: usize = 8;
const ROLLER_CENTERS: [f32; 3] = [-0.286, 0.0, 0.286];
// Two rails with markings, three roller skins, and a six-sided payload.
const MAX_QUADS: usize = 2 * (6 + 2) + ROLLER_CENTERS.len() * ROLLER_FACETS + 6;
const QUAD_INDICES: [u16; MAX_QUADS * 6] = quad_indices();

thread_local! {
    static VERTICES: RefCell<Vec<Vertex>> = RefCell::new(Vec::with_capacity(MAX_QUADS * 4));
}

/// Submit Workshop details to the active world camera, after the solid terrain.
pub fn draw(pos: Pos, machine: &Machine, time: f32, phase: f32, atlas: &Atlas, ambient: Vec3) {
    let origin = Vec3::from_array(pos.map(|n| n as f32)) + vec3(0.5, 0.0, 0.5);
    let forward = Vec3::from_array(machine.facing.offset().map(|n| n as f32));
    let variation = pos[0].rem_euclid(17) as f32 * 0.67 + pos[2].rem_euclid(13) as f32 * 0.43;

    VERTICES.with_borrow_mut(|vertices| {
        vertices.clear();
        let mut detail = Detail {
            vertices,
            origin,
            forward,
            right: Vec3::Y.cross(forward),
            ambient,
        };
        match machine.kind {
            MachineKind::Runway => runway(&mut detail, machine, time + variation, phase),
            MachineKind::Kiln => kiln(&mut detail, machine, time + variation),
        }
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

fn runway(detail: &mut Detail<'_>, machine: &Machine, time: f32, phase: f32) {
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
    if let Some(payload) = machine.stack(Slot::Output) {
        // Shrink the silhouette into each end of the belt without entering a
        // neighboring voxel. A transfer changes which runway draws the stack.
        let phase = if moving { phase.clamp(0.0, 1.0) } else { 0.5 };
        let edge = (phase.min(1.0 - phase) * 8.0).min(1.0);
        let size = edge * edge * (3.0 - 2.0 * edge);
        if size > 0.01 {
            let z = (phase - 0.5) * 0.89;
            detail.cuboid(
                vec3(-0.108 * size, 1.089, z - 0.103 * size),
                vec3(0.108 * size, 1.089 + 0.169 * size, z + 0.103 * size),
                WHITE,
                Some(payload.block),
            );
        }
    }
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

impl Detail<'_> {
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
