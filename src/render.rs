use std::collections::{HashMap, HashSet};

use macroquad::miniquad::{
    self as mq, BufferLayout, BufferSource, BufferType, BufferUsage, Comparison, CullFace,
    PassAction, Pipeline, PipelineParams, ShaderId, ShaderMeta, UniformBlockLayout, UniformDesc,
    UniformType, UniformsSource, VertexAttribute, VertexFormat,
};
use macroquad::prelude::*;

use crate::art::Atlas;
use crate::player::Player;
use crate::session::Terrain;
use crate::world::{self, Block, Pos, Realm, Region};

pub const VIEW: i32 = 4;
const REBUILD_MARGIN: i32 = VIEW + 2;
const QUAD_LIMIT: usize = (u16::MAX as usize + 1) / 4;

struct Face {
    normal: Pos,
    origin: Pos,
    u: Pos,
    v: Pos,
    light: f32,
}

const FACES: [Face; 6] = [
    Face {
        normal: [1, 0, 0],
        origin: [1, 1, 1],
        u: [0, 0, -1],
        v: [0, -1, 0],
        light: 0.86,
    },
    Face {
        normal: [-1, 0, 0],
        origin: [0, 1, 0],
        u: [0, 0, 1],
        v: [0, -1, 0],
        light: 0.71,
    },
    Face {
        normal: [0, 1, 0],
        origin: [0, 1, 0],
        u: [1, 0, 0],
        v: [0, 0, 1],
        light: 1.00,
    },
    Face {
        normal: [0, -1, 0],
        origin: [0, 0, 1],
        u: [1, 0, 0],
        v: [0, 0, -1],
        light: 0.60,
    },
    Face {
        normal: [0, 0, 1],
        origin: [0, 1, 1],
        u: [1, 0, 0],
        v: [0, -1, 0],
        light: 0.78,
    },
    Face {
        normal: [0, 0, -1],
        origin: [1, 1, 0],
        u: [-1, 0, 0],
        v: [0, -1, 0],
        light: 0.94,
    },
];

struct Atmosphere {
    high: Color,
    horizon: Color,
    ground: Color,
    sun: Color,
}

fn atmosphere(realm: Realm) -> Atmosphere {
    match realm {
        Realm::Lowlands => Atmosphere {
            high: color_u8!(91, 145, 159, 255),
            horizon: color_u8!(204, 207, 165, 255),
            ground: color_u8!(151, 167, 146, 255),
            sun: color_u8!(255, 227, 166, 255),
        },
        Realm::Cinderdeep => Atmosphere {
            high: color_u8!(44, 27, 38, 255),
            horizon: color_u8!(132, 66, 58, 255),
            ground: color_u8!(55, 37, 46, 255),
            sun: color_u8!(255, 154, 89, 255),
        },
        Realm::Skyreach => Atmosphere {
            high: color_u8!(103, 111, 178, 255),
            horizon: color_u8!(231, 183, 162, 255),
            ground: color_u8!(159, 174, 218, 255),
            sun: color_u8!(252, 227, 207, 255),
        },
    }
}

#[repr(C)]
struct TerrainVertex {
    position: [f32; 3],
    uv: [f32; 2],
    color: [u8; 4],
}

#[derive(Default)]
struct Mesh {
    vertices: Vec<TerrainVertex>,
    indices: Vec<u16>,
}

struct ResidentMesh {
    vertex: mq::BufferId,
    index: mq::BufferId,
    texture: mq::TextureId,
    indices: i32,
}

impl ResidentMesh {
    fn upload(mesh: &Mesh, texture: mq::TextureId) -> Self {
        // Terrain and HUD share the window's graphics context on the render thread.
        let gl = unsafe { get_internal_gl() }.quad_context;
        Self {
            vertex: gl.new_buffer(
                BufferType::VertexBuffer,
                BufferUsage::Immutable,
                BufferSource::slice(&mesh.vertices),
            ),
            index: gl.new_buffer(
                BufferType::IndexBuffer,
                BufferUsage::Immutable,
                BufferSource::slice(&mesh.indices),
            ),
            texture,
            indices: mesh.indices.len() as i32,
        }
    }

    fn draw(&self, gl: &mut dyn mq::RenderingBackend) {
        gl.apply_bindings_from_slice(&[self.vertex], self.index, &[self.texture]);
        gl.draw(0, self.indices, 1);
    }
}

impl Drop for ResidentMesh {
    fn drop(&mut self) {
        let gl = unsafe { get_internal_gl() }.quad_context;
        gl.delete_buffer(self.vertex);
        gl.delete_buffer(self.index);
    }
}

#[repr(C)]
struct TerrainUniforms {
    projection: [f32; 16],
    eye: [f32; 3],
    fog: [f32; 3],
    time: f32,
}

pub struct Renderer {
    meshes: HashMap<Region, Vec<ResidentMesh>>,
    dirty: HashSet<Region>,
    chunk_shader: ShaderId,
    chunk_pipeline: Pipeline,
    sky_material: Material,
    center: Region,
}

impl Renderer {
    pub fn new() -> Self {
        let gl = unsafe { get_internal_gl() }.quad_context;
        let chunk_shader = gl
            .new_shader(
                mq::ShaderSource::Glsl {
                    vertex: CHUNK_VERTEX,
                    fragment: CHUNK_FRAGMENT,
                },
                ShaderMeta {
                    images: vec!["Texture".into()],
                    uniforms: UniformBlockLayout {
                        uniforms: vec![
                            UniformDesc::new("Projection", UniformType::Mat4),
                            UniformDesc::new("Eye", UniformType::Float3),
                            UniformDesc::new("Fog", UniformType::Float3),
                            UniformDesc::new("Time", UniformType::Float1),
                        ],
                    },
                },
            )
            .expect("terrain shaders must compile");
        let chunk_pipeline = gl.new_pipeline(
            &[BufferLayout {
                stride: std::mem::size_of::<TerrainVertex>() as i32,
                ..Default::default()
            }],
            &[
                VertexAttribute::new("position", VertexFormat::Float3),
                VertexAttribute::new("texcoord", VertexFormat::Float2),
                VertexAttribute::new("color0", VertexFormat::Byte4),
            ],
            chunk_shader,
            PipelineParams {
                depth_test: Comparison::LessOrEqual,
                depth_write: true,
                cull_face: CullFace::Back,
                ..Default::default()
            },
        );
        let sky_material = load_material(
            ShaderSource::Glsl {
                vertex: SKY_VERTEX,
                fragment: SKY_FRAGMENT,
            },
            MaterialParams {
                uniforms: vec![
                    UniformDesc::new("High", UniformType::Float3),
                    UniformDesc::new("Horizon", UniformType::Float3),
                    UniformDesc::new("Ground", UniformType::Float3),
                    UniformDesc::new("Sun", UniformType::Float3),
                    UniformDesc::new("Camera", UniformType::Float4),
                    UniformDesc::new("Time", UniformType::Float1),
                ],
                ..Default::default()
            },
        )
        .expect("sky shaders must compile");
        Self {
            meshes: HashMap::new(),
            dirty: HashSet::new(),
            chunk_shader,
            chunk_pipeline,
            sky_material,
            center: [0, 0],
        }
    }

    pub fn clear(&mut self) {
        self.meshes.clear();
        self.dirty.clear();
    }

    pub fn invalidate(&mut self, pos: Pos) {
        // Keep the previous surface until the edited chunk and its dependent borders rebuild.
        for dx in [-1, 0, 1] {
            for dz in [-1, 0, 1] {
                let region = world::region_at([pos[0] + dx, pos[1], pos[2] + dz]);
                if self.meshes.contains_key(&region) {
                    self.dirty.insert(region);
                }
            }
        }
    }

    pub fn stream(&mut self, terrain: &mut Terrain, atlas: &Atlas, position: Vec3, budget: usize) {
        let center = world::region_at(position.floor().as_ivec3().to_array());
        if center != self.center {
            self.center = center;
            self.meshes
                .retain(|p, _| region_distance(*p, center) <= VIEW + 1);
            self.dirty.retain(|p| self.meshes.contains_key(p));
            terrain
                .chunks
                .retain(|p, _| region_distance(*p, center) <= REBUILD_MARGIN);
        }

        for x in -1..=1 {
            for z in -1..=1 {
                terrain.prepare([center[0] + x, center[1] + z]);
            }
        }
        // Neighboring face sets transition in the same frame at chunk seams.
        for p in std::mem::take(&mut self.dirty) {
            self.rebuild(terrain, atlas, p);
        }

        let mut queued = 0;
        'rings: for radius in 0..=VIEW {
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if queued >= budget {
                        break 'rings;
                    }
                    if dx.abs().max(dz.abs()) != radius {
                        continue;
                    }
                    let p = [center[0] + dx, center[1] + dz];
                    if self.meshes.contains_key(&p) {
                        continue;
                    }
                    self.rebuild(terrain, atlas, p);
                    queued += 1;
                }
            }
        }
    }

    fn rebuild(&mut self, terrain: &mut Terrain, atlas: &Atlas, p: Region) {
        for hx in -1..=1 {
            for hz in -1..=1 {
                terrain.prepare([p[0] + hx, p[1] + hz]);
            }
        }
        let texture = atlas.texture.raw_miniquad_id();
        let meshes = build_meshes(terrain, atlas, p);
        self.meshes.insert(
            p,
            meshes
                .iter()
                .map(|mesh| ResidentMesh::upload(mesh, texture))
                .collect(),
        );
    }

    pub fn chunk_count(&self) -> usize {
        self.meshes.len()
    }

    pub fn draw(&self, player: &Player, realm: Realm, time: f32, bob: f32) {
        let a = atmosphere(realm);
        let direction = player.direction();
        let eye = player.eye() + Vec3::Y * bob;
        let fov = 69.0f32.to_radians();
        let half_fov = (fov * 0.5).tan();
        let horizontal_scale = half_fov * screen_width() / screen_height();
        let realm_code = match realm {
            Realm::Lowlands => 0.0,
            Realm::Cinderdeep => 1.0,
            Realm::Skyreach => 2.0,
        };

        clear_background(a.horizon);
        self.sky_material.set_uniform("High", rgb(a.high));
        self.sky_material.set_uniform("Horizon", rgb(a.horizon));
        self.sky_material.set_uniform("Ground", rgb(a.ground));
        self.sky_material.set_uniform("Sun", rgb(a.sun));
        self.sky_material.set_uniform(
            "Camera",
            vec4(player.yaw, player.pitch, horizontal_scale, realm_code),
        );
        self.sky_material.set_uniform("Time", time);
        gl_use_material(&self.sky_material);
        draw_rectangle(0.0, 0.0, screen_width(), screen_height(), WHITE);
        gl_use_default_material();

        let camera = Camera3D {
            position: eye,
            target: eye + direction,
            up: Vec3::Y,
            fovy: fov,
            z_near: 0.055,
            z_far: 160.0,
            ..Default::default()
        };
        set_camera(&camera);
        let gl = unsafe { get_internal_gl() }.quad_context;
        gl.begin_default_pass(PassAction::Nothing);
        gl.apply_pipeline(&self.chunk_pipeline);
        gl.apply_uniforms(UniformsSource::table(&TerrainUniforms {
            projection: camera.matrix().to_cols_array(),
            eye: eye.to_array(),
            fog: rgb(a.horizon).to_array(),
            time,
        }));
        let bearing = vec2(direction.x, direction.z).normalize_or_zero();
        let camera_pos = vec2(eye.x, eye.z);
        for (&p, meshes) in &self.meshes {
            let frame = world::SIDE as f32;
            let v = (vec2(p[0] as f32, p[1] as f32) + 0.5) * frame - camera_pos;
            if region_distance(p, self.center) <= VIEW
                && (v.length_squared() <= 29.0 * 29.0
                    || v.normalize_or_zero().dot(bearing) >= -0.22
                    || direction.y.abs() > 0.8)
            {
                for mesh in meshes {
                    mesh.draw(gl);
                }
            }
        }
        gl.end_render_pass();
    }

    pub fn outline(pos: Pos, time: f32) {
        let center = Vec3::from_array(pos.map(|v| v as f32)) + 0.5;
        let mut color = color_u8!(245, 220, 160, 255);
        color.a = 0.64 + 0.23 * (4.0 * time).sin().abs();
        draw_cube_wires(center, Vec3::splat(1.007), color);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.meshes.clear();
        let gl = unsafe { get_internal_gl() }.quad_context;
        gl.delete_pipeline(self.chunk_pipeline);
        gl.delete_shader(self.chunk_shader);
    }
}

fn rgb(c: Color) -> Vec3 {
    vec3(c.r, c.g, c.b)
}

pub fn region_distance(a: Region, b: Region) -> i32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

struct Neighborhood {
    cells: Vec<Block>,
}

impl Neighborhood {
    const WIDTH: usize = (world::SIDE + 2) as usize;
    const HEIGHT: usize = (world::MAX_Y - world::MIN_Y + 2) as usize;

    fn around(terrain: &Terrain, origin: Pos) -> Self {
        let mut cells = Vec::with_capacity(Self::WIDTH * Self::WIDTH * Self::HEIGHT);
        for y in world::MIN_Y - 1..=world::MAX_Y {
            for z in -1..=world::SIDE {
                for x in -1..=world::SIDE {
                    cells.push(terrain.sample([origin[0] + x, y, origin[2] + z]));
                }
            }
        }
        Self { cells }
    }

    #[inline]
    fn get(&self, p: Pos) -> Block {
        let [x, y, z] = p;
        self.cells[((y - world::MIN_Y + 1) as usize * Self::WIDTH + (z + 1) as usize) * Self::WIDTH
            + (x + 1) as usize]
    }
}

fn build_meshes(terrain: &Terrain, atlas: &Atlas, region: Region) -> Vec<Mesh> {
    let origin = [region[0] * world::SIDE, 0, region[1] * world::SIDE];
    let cached = Neighborhood::around(terrain, origin);
    let mut meshes = Vec::new();
    let mut mesh = Mesh::default();
    for y in world::MIN_Y..world::MAX_Y {
        for z in 0..world::SIDE {
            for x in 0..world::SIDE {
                let p = [x, y, z];
                let block = cached.get(p);
                if block == Block::Air {
                    continue;
                }
                for face in &FACES {
                    let adjacent = add(p, face.normal);
                    let other = cached.get(adjacent);
                    if !face_visible(block, other) {
                        continue;
                    }
                    if mesh.vertices.len() >= 4 * QUAD_LIMIT {
                        meshes.push(mesh);
                        mesh = Mesh::default();
                    }
                    let uv = atlas.uv(block, face.normal);
                    let start = add(add(origin, p), face.origin);
                    let fluid = block.is_liquid();
                    let emitting = matches!(
                        block,
                        Block::Crystal | Block::Lamp | Block::Gate | Block::Anchor | Block::Ember
                    );
                    let flag = if fluid {
                        0.5
                    } else if emitting {
                        1.0
                    } else {
                        0.0
                    };
                    let index = mesh.vertices.len() as u16;
                    for (n, (u, v)) in [(0, 0), (1, 0), (1, 1), (0, 1)].into_iter().enumerate() {
                        let corner = add(start, add(scale(face.u, u), scale(face.v, v)));
                        let mut vertex = Vec3::from_array(corner.map(|v| v as f32));
                        if fluid && corner[1] > y && cached.get([x, y + 1, z]) == Block::Air {
                            vertex.y -= 0.16;
                        }
                        let first = add(adjacent, scale(face.u, 2 * u - 1));
                        let second = add(adjacent, scale(face.v, 2 * v - 1));
                        let diagonal = add(first, scale(face.v, 2 * v - 1));
                        let ao = corner_light(
                            cached.get(first),
                            cached.get(second),
                            cached.get(diagonal),
                        );
                        let shade = if emitting {
                            0.95 * face.light.sqrt()
                        } else {
                            face.light * ao
                        };
                        mesh.vertices.push(TerrainVertex {
                            position: vertex.to_array(),
                            uv: uv[n].to_array(),
                            color: Color::new(shade, shade, shade, flag).into(),
                        });
                    }
                    mesh.indices
                        .extend([index, index + 2, index + 1, index, index + 3, index + 2]);
                    if fluid && face.normal[1] == 1 {
                        // A submerged camera sees the underside of the same animated surface.
                        mesh.indices.extend([
                            index,
                            index + 1,
                            index + 2,
                            index,
                            index + 2,
                            index + 3,
                        ]);
                    }
                }
            }
        }
    }
    if !mesh.indices.is_empty() {
        meshes.push(mesh);
    }
    meshes
}

fn face_visible(block: Block, other: Block) -> bool {
    if other == Block::Air {
        return true;
    }
    if block.is_liquid() {
        return !other.is_liquid() && !other.opaque();
    }
    block != other && !other.opaque()
}

fn corner_light(a: Block, b: Block, c: Block) -> f32 {
    let occupancy = if a.opaque() && b.opaque() {
        3
    } else {
        u8::from(a.opaque()) + u8::from(b.opaque()) + u8::from(c.opaque())
    };
    1.0 - 0.125 * occupancy as f32
}

fn add(a: Pos, b: Pos) -> Pos {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: Pos, s: i32) -> Pos {
    [a[0] * s, a[1] * s, a[2] * s]
}

const CHUNK_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
uniform mat4 Projection;
varying vec3 world;
varying vec2 tile;
varying vec4 light;
void main() {
    vec4 p = vec4(position, 1.0);
    gl_Position = Projection * p;
    world = p.xyz;
    tile = texcoord;
    light = color0 / 255.0;
}
"#;

const CHUNK_FRAGMENT: &str = r#"#version 100
precision mediump float;
uniform sampler2D Texture;
uniform vec3 Eye;
uniform vec3 Fog;
uniform float Time;
varying vec3 world;
varying vec2 tile;
varying vec4 light;
void main() {
    vec3 ink = texture2D(Texture, tile).rgb * light.rgb;
    if (light.a > 0.35 && light.a < 0.65) {
        vec2 p = floor(world.xz * 16.0) / 16.0;
        float ripple = sin(p.x * 2.4 + p.y * 1.4 - Time * 1.25) *
                       cos(p.y * 3.2 - p.x * 0.45 + Time * 0.9);
        ink += vec3(0.045, 0.075, 0.077) * smoothstep(0.5, 0.97, ripple);
    } else if (light.a > 0.65) {
        ink *= 1.02 + 0.12 * sin(Time * 2.0 + world.x * 0.73 + world.z * 0.61);
    }
    float d = distance(world, Eye);
    float fog = smoothstep(24.0, 76.0, d);
    gl_FragColor = vec4(mix(ink, Fog, fog * 0.99), 1.0);
}
"#;

const SKY_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
uniform mat4 Model;
uniform mat4 Projection;
varying vec2 plane;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    plane = texcoord;
}
"#;

const SKY_FRAGMENT: &str = r#"#version 100
precision mediump float;
uniform vec3 High;
uniform vec3 Horizon;
uniform vec3 Ground;
uniform vec3 Sun;
uniform vec4 Camera;
uniform float Time;
varying vec2 plane;

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(51.7, 23.9))) * 724.7);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

void main() {
    float altitude = Camera.y + (0.5 - plane.y) * 1.20;
    float azimuth = Camera.x + (plane.x - 0.5) * Camera.z * 1.72;
    vec3 sky = mix(Horizon, High, smoothstep(0.015, 0.67, altitude));
    sky = mix(sky, Ground, smoothstep(0.02, 0.45, -altitude));
    vec2 sun_delta = vec2(sin(azimuth + 0.32), altitude - 0.27);
    float sun_dist = length(sun_delta);
    float facing_sun = step(0.0, cos(azimuth + 0.32));
    sky = mix(sky, Sun, facing_sun * (1.0 - smoothstep(0.03, 0.33, sun_dist)) * 0.52);

    float moon_strength = Camera.w > 0.5 && Camera.w < 1.5 ? 0.34 : 0.89;
    vec2 pixel_sun = floor(sun_delta * 188.0) / 188.0;
    float sun = 1.0 - smoothstep(0.042, 0.048, length(pixel_sun));
    sky = mix(sky, Sun, sun * moon_strength * facing_sun);

    float bands = sin(altitude * 35.0 + sin(azimuth * 2.4) * 1.0);
    vec2 whorl = vec2(azimuth * 9.0 + Time * 0.020, altitude * 31.0);
    float clouds = noise(whorl) * 0.71 + noise(whorl * 2.4) * 0.22 + bands * 0.075;
    float cloud = smoothstep(0.53, 0.72, clouds);
    float cloud_mask = smoothstep(0.04, 0.16, altitude) * (1.0 - smoothstep(0.49, 0.91, altitude));
    if (Camera.w > 1.5) {
        cloud_mask += (1.0 - smoothstep(-0.49, -0.13, altitude)) * 0.82;
    }
    vec3 cloud_tint = mix(Horizon, Sun, 0.43);
    sky = mix(sky, cloud_tint, cloud * cloud_mask * 0.65);
    gl_FragColor = vec4(sky, 1.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_interfaces_are_removed_but_land_meets_water_and_air() {
        assert!(!face_visible(Block::Stone, Block::Grass));
        assert!(!face_visible(Block::Water, Block::Water));
        assert!(face_visible(Block::Stone, Block::Water));
        assert!(face_visible(Block::Stone, Block::Air));
        assert!(!face_visible(Block::Water, Block::Stone));
    }

    #[test]
    fn face_winding_matches_each_exterior_normal() {
        for face in &FACES {
            let u = Vec3::from_array(face.u.map(|v| v as f32));
            let v = Vec3::from_array(face.v.map(|v| v as f32));
            assert_eq!(v.cross(u), Vec3::from_array(face.normal.map(|v| v as f32)));
        }
    }
}
