//! Local, world-space precipitation for the three realms.

use std::f32::consts::TAU;

use macroquad::math::{DVec2, DVec3};
use macroquad::miniquad::{self as mq, gl};
use macroquad::prelude::*;

use crate::environment::{self, Weather, WeatherKind};
use crate::player::Player;
use crate::session::Terrain;

const RADIUS: f32 = 19.0;
const HEIGHT: f32 = 12.0;
const COLUMN_RADIUS: i32 = 21;
const COLUMN_SIDE: usize = (2 * COLUMN_RADIUS + 1) as usize;
const MAX_PARTICLES: usize = 768;
const MAX_VERTICES: usize = MAX_PARTICLES * 12;
const MAX_INDICES: usize = MAX_PARTICLES * 15;

pub struct WeatherArt {
    mesh: Mesh,
    cover: Cover,
    drift: Option<Drift>,
    gpu: Option<WeatherPass>,
}

impl WeatherArt {
    pub fn new() -> Self {
        Self {
            mesh: Mesh {
                vertices: Vec::with_capacity(MAX_VERTICES),
                indices: Vec::with_capacity(MAX_INDICES),
            },
            cover: Cover {
                origin: IVec2::ZERO,
                heights: [i32::MIN; COLUMN_SIDE * COLUMN_SIDE],
            },
            drift: None,
            gpu: None,
        }
    }

    /// Draw with the world camera active, after opaque world geometry.
    pub fn draw(&mut self, weather: Weather, player: &Player, terrain: &Terrain) {
        let eye = player.eye();
        if !weather.seconds.is_finite() || !eye.is_finite() {
            return;
        }
        let field = Field::for_kind(weather.kind);
        let wind = if weather.wind.is_finite() {
            weather.wind.clamp_length_max(12.0)
        } else {
            Vec2::ZERO
        };
        let seconds = f64::from(weather.seconds.max(0.0));
        let flow = field.breeze + wind;
        let displacement = self.advect(weather.kind, terrain.seed, seconds, flow);
        if !weather.density.is_finite() || weather.density <= 0.0 {
            return;
        }
        let projection = unsafe { get_internal_gl() }.quad_gl.get_projection_matrix();
        let w = projection.row(3);
        let x = projection.row(0);
        let y = projection.row(1);
        let frame = Frame {
            eye,
            sides: [w + x, w - x, w + y, w - y].map(|plane| plane / plane.truncate().length()),
            density: weather.density.min(1.0),
            velocity: vec3(flow.x, -field.fall, flow.y),
            // Reduce the clock by whole turns before evaluating particle flutter.
            phase: seconds.rem_euclid(f64::from(TAU) * 10.0) as f32 * 0.1,
            light: Lighting::new(terrain, seconds),
        };
        self.assemble(weather.kind, terrain, &frame, field, displacement, seconds);
        if !self.mesh.indices.is_empty() {
            self.gpu
                .get_or_insert_with(WeatherPass::new)
                .draw(&self.mesh, projection);
        }
    }

    fn advect(&mut self, kind: WeatherKind, seed: u64, seconds: f64, flow: Vec2) -> DVec2 {
        let offset = self
            .drift
            .as_ref()
            .filter(|last| last.kind == kind && last.seed == seed && last.seconds <= seconds)
            .map_or(DVec2::ZERO, |last| {
                // Integrate velocity rather than using the current wind as a multiplier
                // for elapsed game time. Bound catch-up after a skipped render interval.
                let dt = (seconds - last.seconds).min(0.25);
                last.offset + (last.flow + flow).as_dvec2() * (0.5 * dt)
            });
        self.drift = Some(Drift {
            kind,
            seed,
            seconds,
            flow,
            offset,
        });
        offset
    }

    fn assemble(
        &mut self,
        kind: WeatherKind,
        terrain: &Terrain,
        frame: &Frame,
        field: Field,
        displacement: DVec2,
        seconds: f64,
    ) {
        self.mesh.vertices.clear();
        self.mesh.indices.clear();
        self.cover.reset(frame.eye);

        // The lattice moves through the world. The eye only selects which cells to
        // visit. Particles retain their identities when the player crosses a cell.
        let translation = DVec3::new(
            displacement.x,
            -f64::from(field.fall) * seconds,
            displacement.y,
        );
        let cell = field.cell.as_dvec3();
        let eye = frame.eye.as_dvec3();
        let extent = DVec3::new(
            f64::from(RADIUS + 0.65),
            f64::from(HEIGHT + 0.65),
            f64::from(RADIUS + 0.65),
        );
        let first = ((eye - extent - translation) / cell).floor().as_i64vec3();
        let last = ((eye + extent - translation) / cell).floor().as_i64vec3();
        let salt = terrain.seed ^ field.salt;
        let flutters = kind != WeatherKind::Rain;
        let mut count = 0;

        for z in first.z..=last.z {
            for x in first.x..=last.x {
                for y in first.y..=last.y {
                    let bits = cell_bits(salt, x, y, z);
                    let presence = smooth(0.0, 0.24, frame.density * 1.24 - unit(bits, 0));
                    if presence <= 0.0 {
                        continue;
                    }
                    let jitter = DVec3::new(
                        f64::from(unit(bits, 8)),
                        f64::from(unit(bits, 16)),
                        f64::from(unit(bits, 24)),
                    );
                    let base = DVec3::new(x as f64, y as f64, z as f64);
                    let center = ((base + jitter) * cell + translation).as_vec3();
                    // Ash and spindrift never flutter more than half a voxel.
                    if flutters && !frame.in_view(center, 0.51) {
                        continue;
                    }
                    let seed = bits.rotate_right(32);
                    let (center, flutter) = frame.flutter(kind, center, seed);
                    let delta = center - frame.eye;
                    let distance_sq = delta.length_squared();
                    let field_edge = delta.xz().length_squared() / (RADIUS * RADIUS)
                        + delta.y * delta.y / (HEIGHT * HEIGHT);
                    if field_edge >= 1.0 || !frame.in_view(center, 0.0) {
                        continue;
                    }
                    let opacity = presence
                        * (1.0 - smooth(0.46, 1.0, field_edge))
                        * smooth(1.7, 7.0, distance_sq);
                    if opacity < 0.015
                        || self
                            .cover
                            .clearance(terrain, center.y, center.xz().floor().as_ivec2())
                            < -0.55
                    {
                        continue;
                    }
                    let zone = Particle {
                        center,
                        toward_eye: -delta,
                        opacity,
                        seed,
                        flutter,
                    };
                    let visible = match kind {
                        WeatherKind::Rain => {
                            rain(&mut self.mesh, &mut self.cover, terrain, frame, zone)
                        }
                        WeatherKind::Ash => {
                            ash(&mut self.mesh, &mut self.cover, terrain, frame, zone)
                        }
                        WeatherKind::Spindrift => {
                            frost(&mut self.mesh, &mut self.cover, terrain, frame, zone)
                        }
                    };
                    count += usize::from(visible);
                    if count == MAX_PARTICLES {
                        return;
                    }
                }
            }
        }
    }
}

struct Drift {
    kind: WeatherKind,
    seed: u64,
    seconds: f64,
    flow: Vec2,
    offset: DVec2,
}

struct Field {
    cell: Vec3,
    breeze: Vec2,
    fall: f32,
    salt: u64,
}

impl Field {
    fn for_kind(kind: WeatherKind) -> Self {
        match kind {
            WeatherKind::Rain => Self {
                cell: vec3(2.55, 2.40, 2.55),
                breeze: Vec2::ZERO,
                fall: 13.2,
                salt: 0x7d91_cdce_3271_30bd,
            },
            WeatherKind::Ash => Self {
                cell: vec3(2.85, 2.55, 2.85),
                breeze: vec2(0.31, 0.10),
                fall: 0.45,
                salt: 0x3260_297d_772d_d053,
            },
            WeatherKind::Spindrift => Self {
                cell: vec3(2.75, 2.35, 2.75),
                breeze: vec2(0.78, -0.23),
                fall: 0.37,
                salt: 0x9775_9a41_95b3_6f83,
            },
        }
    }
}

struct Frame {
    eye: Vec3,
    sides: [Vec4; 4],
    density: f32,
    velocity: Vec3,
    phase: f32,
    light: Lighting,
}

impl Frame {
    fn in_view(&self, center: Vec3, extra: f32) -> bool {
        let point = center.extend(1.0);
        // Allow room for the tip of a streak beyond its center.
        self.sides
            .iter()
            .all(|side| side.dot(point) >= -(0.75 + extra))
    }

    fn flutter(&self, kind: WeatherKind, center: Vec3, seed: u64) -> (Vec3, f32) {
        let turn = TAU * unit(seed, 0);
        match kind {
            WeatherKind::Rain => (center, turn),
            WeatherKind::Ash => {
                let turn = turn + 19.0 * self.phase;
                let (s, c) = turn.sin_cos();
                (center + vec3(0.33 * s, 0.22 * c, 0.27 * c), turn)
            }
            WeatherKind::Spindrift => {
                let turn = turn + 31.0 * self.phase;
                let (s, c) = turn.sin_cos();
                (center + vec3(0.24 * c, 0.32 * s, 0.28 * c), turn)
            }
        }
    }
}

struct Lighting {
    key: Vec3,
    daylight: f32,
    tint: Vec3,
}

impl Lighting {
    fn new(terrain: &Terrain, seconds: f64) -> Self {
        let tick = (seconds * crate::SIM_HZ as f64).round() as u64;
        let light = environment::light(terrain.realm, tick);
        let (azimuth_sin, azimuth_cos) = light.azimuth.sin_cos();
        let (altitude_sin, altitude_cos) = light.altitude.abs().max(0.12).sin_cos();
        let side = if light.altitude >= 0.0 { 1.0 } else { -1.0 };
        Self {
            key: vec3(
                side * altitude_cos * azimuth_sin,
                altitude_sin,
                side * altitude_cos * azimuth_cos,
            ),
            daylight: light.daylight,
            tint: vec3(0.46, 0.55, 0.77)
                .lerp(Vec3::ONE, light.daylight)
                .lerp(vec3(1.0, 0.71, 0.57), light.twilight * 0.48),
        }
    }
}

struct Particle {
    center: Vec3,
    toward_eye: Vec3,
    opacity: f32,
    seed: u64,
    flutter: f32,
}

fn rain(mesh: &mut Mesh, cover: &mut Cover, terrain: &Terrain, frame: &Frame, p: Particle) -> bool {
    let axis = frame.velocity.normalize();
    let side = ribbon_side(axis, p.toward_eye);
    let length = (0.40 + 0.56 * unit(p.seed, 8)) * (0.9 + 0.20 * frame.density);
    let width = 0.010 + 0.012 * unit(p.seed, 16);
    let head = p.center + axis * (length * 0.33);
    let positions = [
        p.center - axis * (length * 0.67),
        p.center + side * width,
        p.center + axis * (length * 0.13),
        p.center - side * width,
        head,
    ];
    let opacity = p.opacity * cover.exposure(terrain, &positions);
    if opacity < 0.015 {
        return false;
    }
    let glint = frame.light.key.dot(p.toward_eye.normalize()).max(0.0);
    let silver = vec3(0.63, 0.77, 0.85).lerp(vec3(0.91, 0.96, 0.98), glint * 0.60);
    let silver = silver * frame.light.tint;
    mesh.add(
        positions,
        [
            ink(silver, opacity * 0.02),
            ink(silver * 0.82, opacity * 0.15),
            ink(silver, opacity * 0.76),
            ink(silver * 0.82, opacity * 0.15),
            ink(silver, opacity * 0.30),
        ],
        &[0, 1, 2, 0, 2, 3, 1, 4, 2, 2, 4, 3],
    );
    true
}

fn ash(mesh: &mut Mesh, cover: &mut Cover, terrain: &Terrain, frame: &Frame, p: Particle) -> bool {
    let size = 0.035 + 0.075 * unit(p.seed, 8).powi(2);
    let (yaw_sin, yaw_cos) = (p.flutter + TAU * unit(p.seed, 16)).sin_cos();
    let (roll_sin, roll_cos) = (p.flutter * 2.0 + TAU * unit(p.seed, 24)).sin_cos();
    let long = vec3(yaw_cos, 0.0, yaw_sin);
    let wide = Vec3::Y * roll_cos + long.cross(Vec3::Y) * roll_sin;
    let normal = long.cross(wide);
    let rim = [
        p.center + (long - wide * 0.29) * size,
        p.center + (long * 0.32 + wide * 0.87) * size,
        p.center + (-long * 1.12 + wide * 0.27) * size,
        p.center + (-long * 0.36 - wide * 0.58) * size,
    ];
    let ridge = p.center + (long * 0.13 + normal * 0.36) * size;
    let opacity = p.opacity * cover.exposure(terrain, &[rim[0], rim[1], rim[2], rim[3], ridge]);
    if opacity < 0.015 {
        return false;
    }
    let pale = unit(p.seed, 56);
    let coal = vec3(0.31, 0.22, 0.22);
    let cinder = vec3(0.69, 0.55, 0.50).lerp(vec3(0.94, 0.76, 0.62), pale * pale);
    for i in 0..rim.len() {
        let a = rim[i];
        let b = rim[(i + 1) % rim.len()];
        let mut face = (a - ridge).cross(b - ridge).normalize_or_zero();
        if face.dot(p.toward_eye) < 0.0 {
            face = -face;
        }
        let light = (0.26 + 0.74 * face.dot(frame.light.key).max(0.0)) * frame.light.daylight;
        let color = coal.lerp(cinder, light);
        mesh.add([ridge, a, b], [ink(color, opacity * 0.88); 3], &[0, 1, 2]);
    }
    true
}

fn frost(
    mesh: &mut Mesh,
    cover: &mut Cover,
    terrain: &Terrain,
    frame: &Frame,
    p: Particle,
) -> bool {
    let crystal = unit(p.seed, 8) < 0.24;
    let wind = frame.velocity.xz().length();
    let axis = (frame.velocity + vec3(0.0, 0.34 + 0.76 * p.flutter.cos(), 0.0))
        .try_normalize()
        .unwrap_or(Vec3::X);
    let side = ribbon_side(axis, p.toward_eye);
    let (length, width) = if crystal {
        (
            0.13 + 0.12 * unit(p.seed, 16),
            0.028 + 0.043 * unit(p.seed, 24),
        )
    } else {
        (
            0.22 + 0.19 * unit(p.seed, 16) + 0.031 * wind,
            0.024 + 0.025 * unit(p.seed, 24),
        )
    };
    let long = axis * length;
    let cross = side * width;
    let positions = [
        p.center - long * 0.67 - cross * 0.40,
        p.center - long * 0.26 + cross * 0.70,
        p.center + long * 0.14 + cross * 0.62,
        p.center + long * 0.47 - cross * 0.10,
        p.center - long * 0.04 - cross * 0.93,
        p.center + long * 0.09 + cross * 0.09,
    ];
    let opacity = p.opacity * cover.exposure(terrain, &positions);
    if opacity < 0.015 {
        return false;
    }
    let sky = vec3(0.58, 0.71, 0.90) * frame.light.tint;
    let face = vec3(0.87, 0.95, 1.0) * frame.light.tint;
    let gleam = 0.77 + 0.13 * p.flutter.sin() + 0.10 * axis.dot(frame.light.key).abs();
    mesh.add(
        positions,
        [
            ink(sky, opacity * 0.01),
            ink(sky, opacity * 0.17),
            ink(face, opacity * 0.62),
            ink(face, opacity * if crystal { 0.84 } else { 0.24 }),
            ink(sky, opacity * 0.32),
            ink(face, opacity * gleam),
        ],
        &[0, 1, 5, 1, 2, 5, 2, 3, 5, 3, 4, 5, 4, 0, 5],
    );
    true
}

fn ribbon_side(axis: Vec3, toward_eye: Vec3) -> Vec3 {
    axis.cross(toward_eye)
        .try_normalize()
        .unwrap_or_else(|| axis.any_orthonormal_vector())
}

struct Cover {
    origin: IVec2,
    heights: [i32; COLUMN_SIDE * COLUMN_SIDE],
}

impl Cover {
    fn reset(&mut self, eye: Vec3) {
        self.origin = eye
            .xz()
            .floor()
            .as_ivec2()
            .saturating_sub(IVec2::splat(COLUMN_RADIUS));
        self.heights.fill(i32::MIN);
    }

    fn clearance(&mut self, terrain: &Terrain, y: f32, cell: IVec2) -> f32 {
        let offset = cell.saturating_sub(self.origin);
        let roof = if (0..COLUMN_SIDE as i32).contains(&offset.x)
            && (0..COLUMN_SIDE as i32).contains(&offset.y)
        {
            let height = &mut self.heights[offset.y as usize * COLUMN_SIDE + offset.x as usize];
            if *height == i32::MIN {
                *height = terrain
                    .weather_ceiling(cell.x, cell.y)
                    .unwrap_or(i32::MIN + 1);
            }
            *height
        } else {
            terrain
                .weather_ceiling(cell.x, cell.y)
                .unwrap_or(i32::MIN + 1)
        };
        y - (roof as f32 + 1.0)
    }

    fn exposure(&mut self, terrain: &Terrain, points: &[Vec3]) -> f32 {
        let mut low = points[0];
        let mut high = points[0];
        for &point in &points[1..] {
            low = low.min(point);
            high = high.max(point);
        }
        let bottom = low.floor().as_ivec3();
        let top = high.floor().as_ivec3();
        let mut edge = 0.62_f32;
        for z in bottom.z..=top.z {
            for x in bottom.x..=top.x {
                let gap = self.clearance(terrain, low.y, ivec2(x, z));
                if gap <= 0.0 {
                    return 0.0;
                }
                edge = edge.min(gap);
                // Leaf volumes and water are absent from the opaque ceiling query.
                for y in bottom.y..=top.y {
                    let block = terrain.sample([x, y, z]);
                    if block.solid() || block.is_liquid() {
                        return 0.0;
                    }
                }
            }
        }
        smooth(0.0, 0.62, edge)
    }
}

fn smooth(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn cell_bits(seed: u64, x: i64, y: i64, z: i64) -> u64 {
    let mut bits = seed
        ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ (z as u64).wrapping_mul(0x1656_67b1_9e37_79f9);
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    bits ^ (bits >> 31)
}

fn unit(bits: u64, shift: u32) -> f32 {
    ((bits >> shift) & 255) as f32 / 256.0
}

fn ink(color: Vec3, opacity: f32) -> [u8; 4] {
    Color::new(color.x, color.y, color.z, opacity).into()
}

#[derive(Clone, Copy)]
#[repr(C)]
struct WeatherVertex {
    position: [f32; 3],
    color: [u8; 4],
}

struct Mesh {
    vertices: Vec<WeatherVertex>,
    indices: Vec<u16>,
}

impl Mesh {
    fn add<const N: usize>(&mut self, positions: [Vec3; N], colors: [[u8; 4]; N], indices: &[u16]) {
        let first = self.vertices.len() as u16;
        self.vertices
            .extend(
                positions
                    .into_iter()
                    .zip(colors)
                    .map(|(position, color)| WeatherVertex {
                        position: position.to_array(),
                        color,
                    }),
            );
        self.indices
            .extend(indices.iter().map(|&index| first + index));
    }
}

struct WeatherPass {
    shader: mq::ShaderId,
    pipeline: mq::Pipeline,
    vertex: mq::BufferId,
    index: mq::BufferId,
}

impl WeatherPass {
    fn new() -> Self {
        // The terrain renderer and this pass share the render-thread OpenGL context.
        let backend = unsafe { get_internal_gl() }.quad_context;
        let shader = backend
            .new_shader(
                mq::ShaderSource::Glsl {
                    vertex: VERTEX,
                    fragment: FRAGMENT,
                },
                mq::ShaderMeta {
                    images: Vec::new(),
                    uniforms: mq::UniformBlockLayout {
                        uniforms: vec![mq::UniformDesc::new("Projection", mq::UniformType::Mat4)],
                    },
                },
            )
            .expect("weather shaders must compile");
        let pipeline = backend.new_pipeline(
            &[mq::BufferLayout {
                stride: size_of::<WeatherVertex>() as i32,
                ..Default::default()
            }],
            &[
                mq::VertexAttribute::new("position", mq::VertexFormat::Float3),
                mq::VertexAttribute::new("color0", mq::VertexFormat::Byte4),
            ],
            shader,
            mq::PipelineParams {
                depth_test: mq::Comparison::LessOrEqual,
                depth_write: true,
                color_blend: Some(mq::BlendState::new(
                    mq::Equation::Add,
                    mq::BlendFactor::Value(mq::BlendValue::SourceAlpha),
                    mq::BlendFactor::OneMinusValue(mq::BlendValue::SourceAlpha),
                )),
                alpha_blend: Some(mq::BlendState::new(
                    mq::Equation::Add,
                    mq::BlendFactor::Zero,
                    mq::BlendFactor::One,
                )),
                ..Default::default()
            },
        );
        Self {
            shader,
            pipeline,
            vertex: backend.new_buffer(
                mq::BufferType::VertexBuffer,
                mq::BufferUsage::Stream,
                mq::BufferSource::empty::<WeatherVertex>(MAX_VERTICES),
            ),
            index: backend.new_buffer(
                mq::BufferType::IndexBuffer,
                mq::BufferUsage::Stream,
                mq::BufferSource::empty::<u16>(MAX_INDICES),
            ),
        }
    }

    fn draw(&self, mesh: &Mesh, projection: Mat4) {
        // Flush the queued opaque models before the translucent pass reads depth.
        let mut context = unsafe { get_internal_gl() };
        context.flush();
        let projection = projection.to_cols_array();
        let target = context.quad_gl.get_active_render_pass();
        let backend = context.quad_context;
        backend.buffer_update(self.vertex, mq::BufferSource::slice(&mesh.vertices));
        backend.buffer_update(self.index, mq::BufferSource::slice(&mesh.indices));
        backend.begin_pass(target, mq::PassAction::Nothing);
        backend.apply_pipeline(&self.pipeline);
        backend.apply_bindings_from_slice(&[self.vertex], self.index, &[]);
        backend.apply_uniforms(mq::UniformsSource::table(&projection));
        // Miniquad's GL pipeline ties enabling the depth test to depth_write.
        // Mask writes only for this draw, then restore the context's usual mask.
        unsafe { gl::glDepthMask(gl::GL_FALSE as u8) };
        backend.draw(0, mesh.indices.len() as i32, 1);
        unsafe { gl::glDepthMask(gl::GL_TRUE as u8) };
        backend.end_render_pass();
    }
}

impl Drop for WeatherPass {
    fn drop(&mut self) {
        let backend = unsafe { get_internal_gl() }.quad_context;
        backend.delete_buffer(self.vertex);
        backend.delete_buffer(self.index);
        backend.delete_pipeline(self.pipeline);
        backend.delete_shader(self.shader);
    }
}

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec4 color0;
uniform mat4 Projection;
varying vec4 ink;
void main() {
    gl_Position = Projection * vec4(position, 1.0);
    ink = color0 / 255.0;
}
"#;

const FRAGMENT: &str = r#"#version 100
precision mediump float;
varying vec4 ink;
void main() {
    gl_FragColor = ink;
}
"#;
