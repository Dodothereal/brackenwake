use std::f32::consts::TAU;

use macroquad::prelude::*;

use super::{Animal, KILN_WIDTH_SCALE, Species};

// Macroquad's default index capacity is 5,000, shared by both animals and their shadows.
pub(super) const VERTEX_BUDGET: usize = 4_900;

type Pigment = [u8; 3];

struct Painter<'a> {
    vertices: &'a mut Vec<Vertex>,
    origin: Vec3,
    facing: Quat,
    ambient: Vec3,
    scale: Vec3,
}

pub(super) fn assemble(
    vertices: &mut Vec<Vertex>,
    species: Species,
    animal: &Animal,
    ambient: Vec3,
) {
    let mut paint = Painter {
        vertices,
        origin: animal.position,
        facing: Quat::from_rotation_y(animal.yaw),
        ambient,
        scale: match species {
            Species::Kilnback => vec3(KILN_WIDTH_SCALE, 1.0, KILN_WIDTH_SCALE),
            _ => Vec3::ONE,
        },
    };
    match species {
        Species::Reedcrown => reedcrown(&mut paint, animal),
        Species::Kilnback => kilnback(&mut paint, animal),
        Species::Spindler => spindler(&mut paint, animal),
    }
}

pub(super) fn shadow(vertices: &mut Vec<Vertex>, species: Species, position: Vec3) {
    let center = position + Vec3::Y * 0.008;
    let radius = (species.bounds().x * 0.68).min(species.support_radius() * 0.93);
    let inner = color_u8!(19, 17, 26, 73);
    let outer = color_u8!(19, 17, 26, 0);
    for index in 0..12 {
        let rim = |i| {
            let angle = i as f32 * TAU / 12.0;
            center + vec3(angle.sin(), 0.0, angle.cos()) * radius
        };
        vertices.extend([
            Vertex::new2(center, Vec2::ZERO, inner),
            Vertex::new2(rim(index), Vec2::ZERO, outer),
            Vertex::new2(rim(index + 1), Vec2::ZERO, outer),
        ]);
    }
}

impl Painter<'_> {
    fn face(&mut self, local: [Vec3; 3], pigment: Pigment, emission: f32) {
        let local = local.map(|p| p * self.scale);
        let positions = local.map(|p| self.origin + self.facing * p);
        let normal = self.facing
            * (local[1] - local[0])
                .cross(local[2] - local[0])
                .normalize_or_zero();
        let sun = normal.dot(vec3(-0.49, 0.79, 0.36)).max(0.0);
        let shade = 0.72 + sun * 0.30 + normal.y * 0.09;
        let light = (self.ambient * shade).lerp(Vec3::splat(1.05), emission);
        let [r, g, b] = (Vec3::from_array(pigment.map(f32::from)) * light).to_array();
        let color = Color::from_rgba(r as u8, g as u8, b as u8, 255);
        self.vertices
            .extend(positions.map(|p| Vertex::new2(p, Vec2::ZERO, color)));
    }

    fn quad(&mut self, points: [Vec3; 4], pigment: Pigment, emission: f32) {
        let [a, b, c, d] = points;
        self.face([a, b, c], pigment, emission);
        self.face([a, c, d], pigment, emission);
    }

    // Stations run along local Z, with independent upper and lower shoulders.
    fn loft<const N: usize>(&mut self, stations: [Station; N], palette: [Pigment; 3]) {
        let rings = stations.map(Station::ring);
        let [top, side, bottom] = palette;
        for pair in rings.windows(2) {
            for i in 0..8 {
                let j = (i + 1) % 8;
                let paint = match i {
                    0 | 6 | 7 => top,
                    2..=4 => bottom,
                    _ => side,
                };
                self.quad([pair[0][j], pair[0][i], pair[1][i], pair[1][j]], paint, 0.0);
            }
        }
        let last = rings[N - 1];
        for i in 1..7 {
            self.face([rings[0][0], rings[0][i], rings[0][i + 1]], side, 0.0);
            self.face([last[0], last[i + 1], last[i]], side, 0.0);
        }
    }

    // A tapered, four-facet bone with an orientation stable even for near-vertical limbs.
    fn bone(&mut self, base: Vec3, tip: Vec3, widths: Vec2, pigment: Pigment) {
        let axis = (tip - base).normalize_or_zero();
        let reference = if axis.z.abs() < 0.84 {
            Vec3::Z
        } else {
            Vec3::X
        };
        let u = axis.cross(reference).normalize_or_zero();
        let v = axis.cross(u);
        let dirs = [u, v, -u, -v];
        let a = dirs.map(|d| base + d * widths.x);
        let b = dirs.map(|d| tip + d * widths.y);
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.quad([a[i], a[j], b[j], b[i]], pigment, 0.0);
        }
        self.quad([b[0], b[1], b[2], b[3]], pigment, 0.0);
    }

    // A ridge joins two points on a colored plate and gives it distinct lit faces.
    fn plate(&mut self, rim: [Vec3; 4], ridge: Vec3, main: Pigment, edge: Pigment, glow: f32) {
        for i in 0..4 {
            self.face(
                [rim[i], rim[(i + 1) % 4], ridge],
                if i < 2 { main } else { edge },
                glow,
            );
        }
    }

    fn eye(&mut self, p: Vec3, side: f32, size: f32, iris: Pigment) {
        let x = Vec3::X * (0.012 * side);
        let up = Vec3::Y * size;
        let fore = Vec3::Z * size * 1.24;
        let outline = [p - fore, p - up * 0.68, p + fore, p + up];
        self.plate(outline, p + x, [53, 38, 42], [31, 26, 35], 0.15);
        let p = p + x * 1.13;
        self.plate(
            [
                p - fore * 0.70,
                p - up * 0.52,
                p + fore * 0.68,
                p + up * 0.68,
            ],
            p + x * 0.9,
            iris,
            [46, 34, 32],
            0.50,
        );
        let pupil = p + x * 1.05 + fore * 0.08;
        self.face(
            [pupil - up * 0.40, pupil + fore * 0.34, pupil + up * 0.56],
            [28, 22, 38],
            0.4,
        );
        self.face(
            [pupil + up * 0.28, pupil + up * 0.55, pupil - fore * 0.34],
            [255, 242, 213],
            0.95,
        );
    }
}

#[derive(Clone, Copy)]
struct Station {
    p: Vec3,
    axes: Vec3,
}

impl Station {
    fn ring(self) -> [Vec3; 8] {
        let [w, upper, lower] = self.axes.to_array();
        [
            vec3(0.0, upper, 0.0),
            vec3(w * 0.76, upper * 0.71, 0.0),
            vec3(w, upper * 0.07, 0.0),
            vec3(w * 0.72, -lower * 0.68, 0.0),
            vec3(0.0, -lower, 0.0),
            vec3(-w * 0.72, -lower * 0.68, 0.0),
            vec3(-w, upper * 0.07, 0.0),
            vec3(-w * 0.76, upper * 0.71, 0.0),
        ]
        .map(|p| self.p + p)
    }
}

fn station(z: f32, y: f32, w: f32, upper: f32, lower: f32) -> Station {
    Station {
        p: vec3(0.0, y, z),
        axes: vec3(w, upper, lower),
    }
}

fn at(p: Vec3, z: f32, y: f32, w: f32, upper: f32, lower: f32) -> Station {
    let mut ring = station(z, y, w, upper, lower);
    ring.p += p;
    ring
}

// Through the stance interval the contact point moves back by the distance the root travels.
fn step(animal: &Animal, phase: f32, stride: f32, lift: f32, stance: f32) -> Vec2 {
    let cycle = (animal.gait + phase).rem_euclid(1.0);
    let (fore, up) = if cycle < stance {
        (stance * 0.5 - cycle, 0.0)
    } else {
        let t = (cycle - stance) / (1.0 - stance);
        let swing = t * t * (3.0 - 2.0 * t);
        ((swing - 0.5) * stance, 4.0 * t * (1.0 - t) * lift)
    };
    vec2(fore * stride, up) * animal.motion
}

fn reedcrown(paint: &mut Painter<'_>, animal: &Animal) {
    let [back, flank, belly] = [[125, 83, 48], [194, 123, 66], [226, 181, 120]];
    let sepia = [94, 59, 49];
    let ivory = [246, 222, 169];
    let hoof = [73, 52, 48];
    let sway = (animal.gait * TAU * 2.0).sin() * animal.motion;
    let chew = (animal.age * 8.6).sin();
    let bob = sway * 0.027 + (animal.age * 3.2).sin() * 0.012 - animal.cover * 0.15
        + animal.alarm * 0.025;
    let chest = Vec3::Y * bob;
    let torso = [
        at(chest, -0.53, 0.63, 0.09, 0.11, 0.10),
        at(chest, -0.35, 0.70, 0.255, 0.19, 0.18),
        at(chest, 0.04, 0.69, 0.23, 0.235, 0.205),
        at(chest, 0.31, 0.71, 0.195, 0.195, 0.21),
        at(chest, 0.43, 0.75, 0.11, 0.13, 0.11),
    ];
    paint.loft(torso, [back, flank, belly]);

    let [rump, rib, shoulder] = [torso[1].ring(), torso[2].ring(), torso[3].ring()];
    for (side, upper, lower) in [(-1.0, 7, 6), (1.0, 1, 2)] {
        let surface = |near: [Vec3; 8], far: [Vec3; 8], along: f32, down: f32| {
            near[upper]
                .lerp(far[upper], along)
                .lerp(near[lower].lerp(far[lower], along), down)
                + Vec3::X * (side * 0.009)
        };
        for (start, width) in [(0.24, 0.18), (0.63, 0.14)] {
            paint.quad(
                [
                    surface(rump, rib, start, 0.16),
                    surface(rump, rib, start + width, 0.11),
                    surface(rump, rib, start + width + 0.10, 0.67),
                    surface(rump, rib, start + 0.13, 0.82),
                ],
                [217, 168, 110],
                0.0,
            );
        }
        let fleck = surface(rib, shoulder, 0.46, 0.37);
        paint.face(
            [
                fleck,
                fleck + vec3(0.0, -0.027, 0.028),
                fleck + vec3(-side * 0.006, -0.013, 0.076),
            ],
            [235, 191, 131],
            0.12,
        );
    }

    let tail = chest
        + vec3(
            (animal.age * 4.5).sin() * 0.12,
            0.66 + animal.alarm * 0.13,
            -0.73,
        );
    paint.bone(
        chest + vec3(0.0, 0.76, -0.46),
        tail,
        vec2(0.095, 0.016),
        back,
    );
    paint.bone(
        tail + vec3(0.0, 0.015, 0.06),
        tail - Vec3::Z * 0.06,
        vec2(0.065, 0.013),
        ivory,
    );

    let browse =
        animal.feeding * (0.85 + (animal.age * 4.3).sin() * 0.14) * (1.0 - 0.32 * animal.cover);
    let neck_base = chest + vec3(0.0, 0.72, 0.30);
    let nape = chest + vec3(0.017 * sway, 0.94 - browse * 0.56, 0.45 + browse * 0.065);
    paint.bone(neck_base, nape, vec2(0.226, 0.143), flank);
    paint.bone(
        neck_base + vec3(0.0, -0.108, 0.076),
        nape + vec3(0.0, -0.068, 0.052),
        vec2(0.12, 0.109),
        belly,
    );
    let brow = nape + vec3(0.0, 0.061, 0.017);
    let muzzle = brow + vec3(0.0, -0.075 - browse * 0.107, 0.23);
    let bite = muzzle + vec3(0.0, -0.054 - browse * chew * 0.023, 0.006);
    paint.loft(
        [
            at(brow, -0.12, -0.006, 0.112, 0.097, 0.105),
            at(brow, 0.04, -0.009, 0.156, 0.114, 0.126),
            at(muzzle, -0.065, 0.004, 0.095, 0.071, 0.045),
            at(muzzle, 0.049, -0.002, 0.083, 0.043, 0.027),
        ],
        [back, flank, ivory],
    );
    paint.bone(
        bite - Vec3::Z * 0.13,
        bite + Vec3::Z * 0.048,
        vec2(0.056, 0.052),
        ivory,
    );
    paint.bone(
        muzzle + vec3(0.0, 0.018, 0.031),
        muzzle + vec3(0.0, -0.009, 0.064),
        vec2(0.075, 0.068),
        [74, 52, 49],
    );

    for side in [-1.0, 1.0] {
        let s = Vec3::X * side;
        let ear = brow + s * 0.106 + vec3(0.0, 0.061, -0.068);
        let ear_tip = ear
            + s * (0.22 - animal.alarm * 0.07)
            + vec3(0.0, 0.11 + animal.alarm * 0.09, -0.10 + browse * 0.037);
        paint.plate(
            [
                ear,
                ear_tip - Vec3::Y * 0.047,
                ear_tip,
                ear + Vec3::Y * 0.083,
            ],
            ear.lerp(ear_tip, 0.46) + Vec3::Z * 0.039,
            sepia,
            [198, 129, 97],
            0.0,
        );
        let root = brow + s * 0.086 + vec3(0.0, 0.078, -0.065);
        let elbow = root + s * 0.073 + vec3(0.0, 0.21, -0.075 - browse * 0.16);
        let fork = elbow + s * 0.059 + vec3(0.0, 0.15, -0.09);
        let outer = fork + s * 0.066 + vec3(0.0, 0.094, -0.10);
        let inner = fork - s * 0.047 + vec3(0.0, 0.12, 0.041);
        paint.bone(root, elbow, vec2(0.063, 0.046), [117, 104, 57]);
        paint.bone(elbow, fork, vec2(0.047, 0.029), [152, 145, 83]);
        paint.bone(fork, outer, vec2(0.032, 0.006), [219, 211, 140]);
        paint.bone(elbow.lerp(fork, 0.56), inner, vec2(0.030, 0.004), ivory);
        paint.eye(
            brow + s * 0.143 + vec3(0.0, 0.020, 0.086),
            side,
            0.044,
            [235, 178, 94],
        );

        for front in [false, true] {
            let phase = if (side > 0.0) == front { 0.0 } else { 0.5 };
            let stride = step(animal, phase, Species::Reedcrown.stride(), 0.16, 0.63);
            let z = if front { 0.255 } else { -0.325 };
            let hip = chest + s * 0.149 + vec3(0.0, 0.60, z);
            let foot = s * 0.186 + vec3(0.0, 0.054 + stride.y, z + stride.x);
            let knee =
                hip.lerp(foot, 0.53) + s * 0.046 + Vec3::Z * if front { 0.077 } else { -0.075 };
            let heel = knee.lerp(foot, 0.77) - Vec3::Z * 0.027;
            paint.bone(hip, knee, vec2(0.106, 0.061), flank);
            paint.bone(knee, heel, vec2(0.068, 0.041), belly);
            paint.bone(heel, foot, vec2(0.045, 0.046), sepia);
            paint.loft(
                [
                    at(foot, -0.059, 0.0, 0.058, 0.041, 0.045),
                    at(foot, 0.077, 0.0, 0.067, 0.019, 0.045),
                ],
                [sepia, hoof, hoof],
            );
        }
    }
}

fn kilnback(paint: &mut Painter<'_>, animal: &Animal) {
    let soot = [80, 57, 78];
    let vent = [255, 156, 72];
    let iron = [108, 61, 58];
    let bronze = [172, 103, 78];
    let shell = [141, 91, 94];
    let jade = [108, 168, 155];
    let pulse = (animal.age * 6.2).sin() * 0.10;
    let flare = 0.44 + pulse + animal.alarm * 0.23 - animal.cover * 0.27;
    let arch = ((animal.gait * TAU).cos() * animal.motion * 0.025
        + (animal.age * 3.5).sin() * 0.012
        - animal.cover * 0.10)
        .max(-0.109);
    let body = Vec3::Y * arch;
    paint.loft(
        [
            at(body, -0.67, 0.28, 0.10, 0.06, 0.13),
            at(body, -0.43, 0.33, 0.315, 0.17, 0.19),
            at(body, -0.09, 0.345, 0.37, 0.215, 0.205),
            at(body, 0.27, 0.32, 0.275, 0.162, 0.20),
            at(body, 0.52, 0.28, 0.185, 0.11, 0.12),
        ],
        [iron, soot, [94, 69, 71]],
    );

    for index in 0..4 {
        let width = [0.20, 0.31, 0.37, 0.32][index];
        let z = -0.51 + index as f32 * 0.205;
        let raise = [0.435, 0.57, 0.65, 0.60][index] + arch;
        let lift = ((animal.age * 4.4 - index as f32 * 0.33).sin() + 1.0) * 0.017
            + animal.alarm * 0.075
            - animal.cover * 0.045;
        paint.loft(
            [
                station(z - 0.147, raise - 0.125, width * 0.71, 0.026 + lift, 0.138),
                station(z - 0.055, raise - 0.062, width, 0.072 + lift, 0.204),
                station(z + 0.116, raise - 0.083, width * 0.80, 0.025, 0.12),
            ],
            [if index % 2 == 0 { bronze } else { shell }, iron, soot],
        );
        for side in [-1.0, 1.0] {
            let gill = body + vec3(width * side * 0.99, raise - arch - 0.204, z + 0.033);
            let x = Vec3::X * side;
            paint.plate(
                [
                    gill - Vec3::Z * 0.072,
                    gill - vec3(0.0, 0.052, 0.028),
                    gill + Vec3::Z * 0.066,
                    gill + vec3(0.0, 0.046, 0.014),
                ],
                gill + x * 0.035,
                vent,
                [207, 87, 67],
                flare,
            );
        }
    }

    let head = vec3(
        0.0,
        (arch + 0.021 - animal.feeding * (0.10 - animal.cover * 0.074) - animal.cover * 0.06)
            .max(-0.104),
        0.43 - animal.cover * 0.14,
    );
    paint.loft(
        [
            at(head, -0.11, 0.238, 0.191, 0.117, 0.104),
            at(head, 0.07, 0.246, 0.212, 0.127, 0.126),
            at(head, 0.22, 0.205, 0.149, 0.066, 0.084),
        ],
        [bronze, soot, iron],
    );

    for (side_index, side) in [-1.0, 1.0].into_iter().enumerate() {
        let x = Vec3::X * side;
        let feel = head + x * 0.103 + vec3(0.0, 0.295, 0.151);
        let wave = (animal.age * 6.4 + side * 1.4).sin();
        let joint = feel
            + x * (0.079 + wave * 0.018)
            + vec3(0.0, 0.098 * animal.alarm, 0.12 - animal.cover * 0.065);
        let probe = joint
            + x * 0.061
            + vec3(
                0.0,
                0.044 * wave - animal.feeding * 0.11,
                0.16 - animal.cover * 0.11,
            );
        paint.bone(feel, joint, vec2(0.031, 0.022), shell);
        paint.bone(joint, probe, vec2(0.023, 0.010), jade);
        paint.bone(
            probe - Vec3::Z * 0.05,
            probe,
            vec2(0.033, 0.019),
            [200, 187, 129],
        );
        paint.eye(
            head + x * 0.198 + vec3(0.0, 0.26, 0.088),
            side,
            0.045,
            [255, 192, 109],
        );

        let nip = (animal.age * 11.0 + side * 0.8).cos() * animal.feeding * 0.045;
        let mut jaw = head + x * 0.142 + vec3(0.0, 0.19, 0.162);
        jaw.y = jaw.y.max(0.14);
        let claw = jaw + x * (0.079 + nip) + vec3(0.0, -0.043, 0.113);
        paint.bone(jaw, claw, vec2(0.067, 0.049), jade);
        paint.bone(
            claw,
            claw - x * 0.079 + Vec3::Z * 0.065,
            vec2(0.05, 0.007),
            [187, 201, 168],
        );

        for pair in 0..3 {
            let phase = ((pair + side_index) % 2) as f32 * 0.5;
            let stride = step(
                animal,
                phase,
                Species::Kilnback.stride() / KILN_WIDTH_SCALE,
                0.073,
                0.72,
            );
            let z = -0.37 + pair as f32 * 0.289;
            let hip = body + x * 0.24 + vec3(0.0, 0.276, z);
            let spread = (pair as f32 - 1.0) * 0.123;
            let knee = x * (0.46 - animal.cover * 0.085)
                + vec3(
                    0.0,
                    (arch + 0.21 + stride.y * 0.6).max(0.116),
                    z + spread + stride.x * 0.55,
                );
            let foot = x * (0.56 - animal.cover * 0.11)
                + vec3(0.0, 0.059 + stride.y, z + spread + stride.x);
            paint.bone(hip, knee, vec2(0.115, 0.093), bronze);
            paint.bone(knee, foot, vec2(0.087, 0.061), soot);
            for toe in [-0.061, 0.042] {
                let tip = foot + x * 0.126 + vec3(0.0, -0.026, toe);
                paint.bone(foot, tip, vec2(0.047, 0.022), [172, 140, 125]);
            }
        }
    }
}

fn spindler(paint: &mut Painter<'_>, animal: &Animal) {
    let slate = [99, 100, 147];
    let plum = [115, 93, 142];
    let violet = [167, 162, 201];
    let frost = [224, 224, 223];
    let chalk = [240, 235, 218];
    let coral = [220, 147, 154];
    let gather = (animal.gait * TAU).sin() * animal.motion;
    let sway = (animal.age * 3.3).sin();
    let tuck = animal.cover * 0.13;
    let body = Vec3::Y * (0.045 * gather + sway * 0.008 - tuck);
    paint.loft(
        [
            at(body, -0.55, 0.38, 0.118, 0.11, 0.12),
            at(body, -0.36, 0.44, 0.257, 0.235, 0.25),
            at(body, -0.08, 0.42, 0.207, 0.205, 0.203),
            at(body, 0.16, 0.375, 0.166, 0.15, 0.141),
            at(body, 0.35, 0.42, 0.102, 0.105, 0.118),
        ],
        [violet, frost, slate],
    );

    let tail = body + vec3(0.0, 0.44, -0.46);
    let curl = -gather * 0.19 + sway * 0.10 + 0.12 * animal.alarm;
    let tuft = tail + vec3(curl, 0.027 + animal.alarm * 0.12, -0.38);
    let flag = tuft + vec3(curl * 0.28, 0.085 - tuck * 0.40, -0.15);
    paint.bone(tail, tuft, vec2(0.13, 0.091), plum);
    paint.plate(
        [
            tail - Vec3::X * 0.04,
            tuft - Vec3::X * 0.16,
            flag,
            tuft + Vec3::X * 0.148,
        ],
        tuft + Vec3::Y * 0.083,
        frost,
        violet,
        0.0,
    );
    paint.plate(
        [
            tuft + Vec3::Y * 0.023 - Vec3::X * 0.090,
            flag + vec3(-0.049, -0.036, 0.038),
            flag - Vec3::Z * 0.059,
            tuft + Vec3::Y * 0.032 + Vec3::X * 0.084,
        ],
        flag + vec3(0.0, 0.048, 0.063),
        chalk,
        frost,
        0.0,
    );

    let sniff = (animal.age * 13.0).sin() * animal.feeding;
    let head = vec3(
        sway * 0.025,
        (body.y + 0.46 - animal.feeding * 0.145 + animal.alarm * 0.047).max(0.18),
        0.35,
    );
    paint.loft(
        [
            at(head, -0.153, 0.01, 0.154, 0.156, 0.135),
            at(head, 0.018, 0.001, 0.193, 0.177, 0.148),
            at(head, 0.15, -0.066, 0.137, 0.119, 0.092),
            at(head, 0.22, -0.075 + sniff * 0.012, 0.065, 0.063, 0.054),
        ],
        [slate, violet, chalk],
    );
    let nose = head + vec3(0.0, -0.064 + sniff * 0.017, 0.223);
    paint.plate(
        [
            nose - Vec3::X * 0.067,
            nose - Vec3::Y * 0.049,
            nose + Vec3::X * 0.062,
            nose + Vec3::Y * 0.036,
        ],
        nose + Vec3::Z * 0.043,
        [96, 59, 89],
        [65, 47, 70],
        0.0,
    );

    for side in [-1.0, 1.0] {
        let x = Vec3::X * side;
        let ear = head + x * 0.109 + vec3(0.0, 0.13, -0.057);
        let fold = animal.alarm * 0.35 + animal.cover * 0.29;
        let twitch = (animal.age * 5.2 + side * 1.7).sin() * 0.027;
        let tip = ear
            + x * (0.19 + twitch + fold * 0.44)
            + vec3(
                0.0,
                0.531 - fold - if side > 0.0 { 0.09 } else { 0.0 },
                -0.228 - fold * 0.60,
            );
        let mid = ear.lerp(tip, 0.48);
        let rim = [ear, mid + x * 0.117, tip, mid - x * 0.087];
        paint.plate(rim, mid - Vec3::Z * 0.047, plum, slate, 0.0);
        paint.plate(rim, mid + Vec3::Z * 0.06, violet, frost, 0.0);
        paint.plate(
            [
                ear.lerp(mid, 0.20) + Vec3::Z * 0.03,
                mid + x * 0.076 + Vec3::Z * 0.042,
                tip.lerp(mid, 0.20) + Vec3::Z * 0.032,
                mid - x * 0.048 + Vec3::Z * 0.049,
            ],
            mid + Vec3::Z * 0.080,
            coral,
            [181, 133, 164],
            0.14,
        );
        paint.face(
            [
                mid - x * 0.033 + Vec3::Z * 0.08,
                tip.lerp(mid, 0.26) + Vec3::Z * 0.040,
                mid + Vec3::Z * 0.085,
            ],
            chalk,
            0.12,
        );
        paint.eye(
            head + x * 0.178 + vec3(0.0, -0.002, 0.073),
            side,
            0.049,
            [181, 223, 230],
        );

        let cheek = nose - Vec3::Z * 0.043 + x * 0.084;
        for index in 0..2 {
            let tip = cheek
                + x * (0.102 + index as f32 * 0.022)
                + vec3(0.0, (index as f32 - 0.5) * 0.057, -0.045 + sniff * 0.012);
            paint.bone(cheek, tip, vec2(0.009, 0.002), chalk);
        }

        for front in [false, true] {
            let phase = if front { 0.51 } else { 0.0 } + if side > 0.0 { 0.075 } else { 0.0 };
            let stride = step(
                animal,
                phase,
                Species::Spindler.stride(),
                if front { 0.12 } else { 0.205 },
                0.68,
            );
            let z = if front { 0.233 } else { -0.356 };
            let hip = body + x * 0.119 + vec3(0.0, if front { 0.32 } else { 0.445 }, z);
            let knee_height = if front { 0.175 } else { 0.232 };
            let knee = x * if front { 0.154 } else { 0.226 }
                + vec3(
                    0.0,
                    (body.y + knee_height).max(0.103),
                    z + stride.x * 0.55 + if front { -0.032 } else { 0.098 },
                );
            let toe = x * if front { 0.149 } else { 0.217 }
                + vec3(0.0, 0.048 + stride.y, z + stride.x + 0.027);
            paint.bone(
                hip,
                knee,
                vec2(if front { 0.064 } else { 0.163 }, 0.076),
                if front { violet } else { frost },
            );
            paint.bone(knee, toe, vec2(0.077, 0.047), violet);
            paint.loft(
                [
                    at(toe, -0.068, 0.0, 0.059, 0.044, 0.039),
                    at(
                        toe,
                        if front { 0.077 } else { 0.132 },
                        0.0,
                        0.089,
                        0.019,
                        0.039,
                    ),
                ],
                [chalk, frost, slate],
            );
        }
    }
}
