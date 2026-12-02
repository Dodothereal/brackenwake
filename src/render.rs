use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};

use macroquad::miniquad::{
    self as mq, BufferLayout, BufferSource, BufferType, BufferUsage, Comparison, CullFace,
    PassAction, Pipeline, PipelineParams, ShaderId, ShaderMeta, UniformBlockLayout, UniformDesc,
    UniformType, UniformsSource, VertexAttribute, VertexFormat,
};
use macroquad::prelude::*;

use crate::art::Atlas;
use crate::environment::{Light, Weather, WeatherKind};
use crate::player::Player;
use crate::session::{MeshArea, Terrain};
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
    ambient: [f32; 3],
    fog_band: [f32; 2],
}

struct MeshJob {
    id: u64,
    region: Region,
    area: MeshArea,
}

struct MeshResult {
    id: u64,
    region: Region,
    meshes: Vec<Mesh>,
}

struct MeshWorker {
    inbox: Option<SyncSender<MeshJob>>,
    outbox: Receiver<MeshResult>,
    handle: Option<JoinHandle<()>>,
}

impl MeshWorker {
    fn new() -> Self {
        let (inbox, jobs) = mpsc::sync_channel::<MeshJob>(4);
        let (results, outbox) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("terrain-mesh".into())
            .spawn(move || {
                while let Ok(MeshJob { id, region, area }) = jobs.recv() {
                    let meshes = build_meshes(&area, region);
                    if results.send(MeshResult { id, region, meshes }).is_err() {
                        break;
                    }
                }
            })
            .expect("could not start terrain meshing worker");
        Self {
            inbox: Some(inbox),
            outbox,
            handle: Some(handle),
        }
    }

    fn enqueue(&self, job: MeshJob) -> bool {
        self.inbox
            .as_ref()
            .is_some_and(|inbox| inbox.try_send(job).is_ok())
    }
}

impl Drop for MeshWorker {
    fn drop(&mut self) {
        self.inbox.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub struct Renderer {
    meshes: HashMap<Region, Vec<ResidentMesh>>,
    dirty: HashSet<Region>,
    worker: MeshWorker,
    pending: HashMap<Region, u64>,
    next_id: u64,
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
                            UniformDesc::new("Ambient", UniformType::Float3),
                            UniformDesc::new("FogBand", UniformType::Float2),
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
                    UniformDesc::new("Solar", UniformType::Float4),
                    UniformDesc::new("Weather", UniformType::Float3),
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
            worker: MeshWorker::new(),
            pending: HashMap::new(),
            next_id: 0,
            chunk_shader,
            chunk_pipeline,
            sky_material,
            center: [0, 0],
        }
    }

    pub fn clear(&mut self) {
        self.meshes.clear();
        self.dirty.clear();
        self.pending.clear();
    }

    pub fn invalidate(&mut self, pos: Pos) {
        // Keep the previous surface until the edited chunk and its dependent borders rebuild.
        for dx in [-1, 0, 1] {
            for dz in [-1, 0, 1] {
                let region = world::region_at([pos[0] + dx, pos[1], pos[2] + dz]);
                self.pending.remove(&region);
                if self.meshes.contains_key(&region) {
                    self.dirty.insert(region);
                }
            }
        }
    }

    pub fn prime_view(&mut self, terrain: &mut Terrain, atlas: &Atlas, player: &Player) {
        let first = arrival_regions(player.position, player.direction());
        self.center = first[0];
        let texture = atlas.texture.raw_miniquad_id();
        for region in first {
            if !self.meshes.contains_key(&region) {
                let meshes = build_meshes(&terrain.mesh_area(region), region);
                self.install(region, meshes, texture);
            }
        }
    }

    pub fn stream(
        &mut self,
        terrain: &mut Terrain,
        atlas: &Atlas,
        position: Vec3,
        budget: usize,
        synchronous: bool,
    ) {
        let center = world::region_at(position.floor().as_ivec3().to_array());
        if center != self.center {
            self.center = center;
            self.meshes
                .retain(|p, _| region_distance(*p, center) <= VIEW + 1);
            self.dirty.retain(|p| self.meshes.contains_key(p));
            self.pending
                .retain(|p, _| region_distance(*p, center) <= VIEW);
            terrain
                .chunks
                .retain(|p, _| region_distance(*p, center) <= REBUILD_MARGIN);
        }

        for x in -1..=1 {
            for z in -1..=1 {
                terrain.prepare([center[0] + x, center[1] + z]);
            }
        }
        let texture = atlas.texture.raw_miniquad_id();
        // A seam edit changes both face sets. Swap every affected mesh before drawing.
        for region in std::mem::take(&mut self.dirty) {
            let meshes = build_meshes(&terrain.mesh_area(region), region);
            self.install(region, meshes, texture);
        }
        for _ in 0..budget.min(2) {
            let Ok(result) = self.worker.outbox.try_recv() else {
                break;
            };
            if self.pending.get(&result.region) == Some(&result.id) {
                self.pending.remove(&result.region);
                self.install(result.region, result.meshes, texture);
            }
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
                    let region = [center[0] + dx, center[1] + dz];
                    if self.meshes.contains_key(&region)
                        || (!synchronous && self.pending.contains_key(&region))
                    {
                        continue;
                    }
                    if synchronous {
                        self.pending.remove(&region);
                        let meshes = build_meshes(&terrain.mesh_area(region), region);
                        self.install(region, meshes, texture);
                    } else {
                        if self.pending.len() >= 4 {
                            break 'rings;
                        }
                        let id = self.next_id;
                        self.next_id = self.next_id.wrapping_add(1);
                        let job = MeshJob {
                            id,
                            region,
                            area: terrain.mesh_area(region),
                        };
                        if !self.worker.enqueue(job) {
                            break 'rings;
                        }
                        self.pending.insert(region, id);
                    }
                    queued += 1;
                }
            }
        }
    }

    fn install(&mut self, region: Region, meshes: Vec<Mesh>, texture: mq::TextureId) {
        self.meshes.insert(
            region,
            meshes
                .iter()
                .map(|mesh| ResidentMesh::upload(mesh, texture))
                .collect(),
        );
    }

    pub fn has_current_mesh(&self, pos: Pos) -> bool {
        let region = world::region_at(pos);
        self.meshes.contains_key(&region) && !self.dirty.contains(&region)
    }

    pub fn chunk_count(&self) -> usize {
        self.meshes.len()
    }

    pub fn draw(
        &self,
        player: &Player,
        realm: Realm,
        light: Light,
        weather: Weather,
        time: f32,
        bob: f32,
    ) -> (Frustum, Vec3) {
        let (mut a, ambient) = graded_atmosphere(realm, light);
        let ambient = weather_grade(&mut a, ambient, weather);
        let fog_band = vec2(24.0, 76.0).lerp(vec2(13.0, 53.0), weather.density);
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
            "Solar",
            vec4(
                light.azimuth,
                light.altitude,
                light.daylight,
                light.twilight,
            ),
        );
        self.sky_material.set_uniform(
            "Camera",
            vec4(player.yaw, player.pitch, horizontal_scale, realm_code),
        );
        self.sky_material.set_uniform(
            "Weather",
            vec3(weather.density, weather.wind.x, weather.wind.y),
        );
        self.sky_material.set_uniform("Time", weather.seconds);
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
        let projection = camera.matrix();
        let frustum = Frustum::new(projection);
        gl.apply_uniforms(UniformsSource::table(&TerrainUniforms {
            projection: projection.to_cols_array(),
            eye: eye.to_array(),
            fog: rgb(a.horizon).to_array(),
            time,
            ambient: ambient.to_array(),
            fog_band: fog_band.to_array(),
        }));
        for (&p, meshes) in &self.meshes {
            if region_distance(p, self.center) <= VIEW && frustum.region(p) {
                for mesh in meshes {
                    mesh.draw(gl);
                }
            }
        }
        gl.end_render_pass();
        (frustum, ambient)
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

fn graded_atmosphere(realm: Realm, light: Light) -> (Atmosphere, Vec3) {
    let mut sky = atmosphere(realm);
    if realm == Realm::Cinderdeep {
        let tide = light.daylight;
        sky.high = color(vec3(0.13, 0.079, 0.13).lerp(rgb(sky.high), tide));
        sky.horizon = color(vec3(0.27, 0.11, 0.15).lerp(rgb(sky.horizon), tide));
        return (sky, vec3(tide, tide * 0.96 + 0.04, tide * 0.94 + 0.06));
    }

    let (zenith, horizon, ground) = match realm {
        Realm::Lowlands => (
            vec3(0.037, 0.069, 0.15),
            vec3(0.12, 0.17, 0.245),
            vec3(0.066, 0.10, 0.17),
        ),
        Realm::Skyreach => (
            vec3(0.076, 0.065, 0.185),
            vec3(0.205, 0.164, 0.32),
            vec3(0.12, 0.145, 0.27),
        ),
        Realm::Cinderdeep => unreachable!(),
    };
    sky.high = color(zenith.lerp(rgb(sky.high), light.daylight));
    sky.horizon = color(
        horizon
            .lerp(rgb(sky.horizon), light.daylight)
            .lerp(vec3(0.87, 0.43, 0.31), light.twilight * 0.58),
    );
    sky.ground = color(ground.lerp(rgb(sky.ground), light.daylight));
    sky.sun = color(rgb(sky.sun).lerp(vec3(1.0, 0.58, 0.37), light.twilight * 0.72));
    let ambient = vec3(0.38, 0.46, 0.65)
        .lerp(Vec3::ONE, light.daylight)
        .lerp(vec3(1.03, 0.71, 0.56), 0.49 * light.twilight);
    (sky, ambient)
}

fn weather_grade(sky: &mut Atmosphere, ambient: Vec3, weather: Weather) -> Vec3 {
    let (haze, terrain) = match weather.kind {
        WeatherKind::Rain => (vec3(0.55, 0.65, 0.68), vec3(0.64, 0.78, 0.84)),
        WeatherKind::Ash => (vec3(0.49, 0.31, 0.25), vec3(0.81, 0.64, 0.56)),
        WeatherKind::Spindrift => (vec3(0.66, 0.66, 0.83), vec3(0.77, 0.83, 0.99)),
    };
    let value = weather.density;
    sky.high = color(rgb(sky.high).lerp(rgb(sky.high) * haze, value * 0.82));
    sky.horizon = color(rgb(sky.horizon).lerp(rgb(sky.horizon) * haze, value * 0.40));
    sky.ground = color(rgb(sky.ground).lerp(rgb(sky.ground) * haze, value * 0.40));
    ambient * Vec3::ONE.lerp(terrain, value)
}

fn color(v: Vec3) -> Color {
    Color::new(v.x, v.y, v.z, 1.0)
}

pub fn tint(color: Color, ambient: Vec3) -> Color {
    let rgb = rgb(color) * ambient;
    Color::new(rgb.x, rgb.y, rgb.z, color.a)
}

fn rgb(c: Color) -> Vec3 {
    vec3(c.r, c.g, c.b)
}

pub fn region_distance(a: Region, b: Region) -> i32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

fn arrival_regions(position: Vec3, direction: Vec3) -> [Region; 4] {
    let center = world::region_at(position.floor().as_ivec3().to_array());
    let forward = if direction.x.abs() > direction.z.abs() {
        [if direction.x > 0.0 { 1 } else { -1 }, 0]
    } else {
        [0, if direction.z > 0.0 { 1 } else { -1 }]
    };
    let edge = world::SIDE as f32;
    let local_center = (Vec2::from_array(center.map(|n| n as f32)) + 0.5) * edge;
    let near = position.xz() - local_center;
    let flank = Vec2::new(forward[1] as f32, -forward[0] as f32);
    let toward_edge = if near.dot(flank) < 0.0 { -1 } else { 1 };
    let side = [forward[1] * toward_edge, -forward[0] * toward_edge];
    [
        center,
        [center[0] + forward[0], center[1] + forward[1]],
        [center[0] + side[0], center[1] + side[1]],
        [
            center[0] + forward[0] + side[0],
            center[1] + forward[1] + side[1],
        ],
    ]
}

pub struct Frustum {
    planes: [(Vec4, Vec3); 6],
}

impl Frustum {
    fn new(projection: Mat4) -> Self {
        let [x, y, z, w] = projection
            .transpose()
            .to_cols_array_2d()
            .map(Vec4::from_array);
        let planes = [w + x, w - x, w + y, w - y, w + z, w - z].map(|p| (p, p.truncate().abs()));
        Self { planes }
    }

    fn bounds(&self, center: Vec3, extents: Vec3) -> bool {
        let center = center.extend(1.0);
        self.planes
            .iter()
            .all(|(plane, normal)| plane.dot(center) + normal.dot(extents) >= 0.0)
    }

    fn region(&self, [x, z]: Region) -> bool {
        let edge = world::SIDE as f32;
        let height = (world::MAX_Y - world::MIN_Y) as f32;
        let center = vec3(
            (x as f32 + 0.5) * edge,
            world::MIN_Y as f32 + height * 0.5,
            (z as f32 + 0.5) * edge,
        );
        self.bounds(center, vec3(edge, height, edge) * 0.5)
    }

    pub fn fixture(&self, pos: Pos) -> bool {
        let center = Vec3::from_array(pos.map(|n| n as f32)) + vec3(0.5, 0.75, 0.5);
        self.bounds(center, vec3(0.55, 0.75, 0.55))
    }
}

struct Neighborhood {
    cells: Vec<Block>,
}

impl Neighborhood {
    const WIDTH: usize = (world::SIDE + 2) as usize;
    const HEIGHT: usize = (world::MAX_Y - world::MIN_Y + 2) as usize;

    fn around(area: &MeshArea) -> Self {
        let mut cells = Vec::with_capacity(Self::WIDTH * Self::WIDTH * Self::HEIGHT);
        for y in world::MIN_Y - 1..=world::MAX_Y {
            for z in -1..=world::SIDE {
                for x in -1..=world::SIDE {
                    cells.push(area.sample([x, y, z]));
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

fn build_meshes(area: &MeshArea, region: Region) -> Vec<Mesh> {
    let origin = [region[0] * world::SIDE, 0, region[1] * world::SIDE];
    let cached = Neighborhood::around(area);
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
                    let uv = Atlas::face_uv(block, face.normal);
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
uniform vec3 Ambient;
uniform vec2 FogBand;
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
    vec3 grade = light.a > 0.65 ? mix(Ambient, vec3(1.0), 0.82) : Ambient;
    ink *= grade;
    float d = distance(world, Eye);
    float fog = smoothstep(FogBand.x, FogBand.y, d);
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
uniform vec4 Solar;
uniform vec3 Weather;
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
    bool cinder = Camera.w > 0.5 && Camera.w < 1.5;
    float sun_angle = azimuth - Solar.x;
    vec2 sun_delta = vec2(sin(sun_angle), altitude - Solar.y);
    float sun_dist = length(sun_delta);
    float facing_sun = step(0.0, cos(sun_angle));
    float above = smoothstep(-0.13, 0.04, Solar.y) * (1.0 - Weather.x * 0.85);
    sky = mix(sky, Sun, facing_sun * above * (1.0 - smoothstep(0.03, 0.33, sun_dist)) * 0.52);

    vec2 pixel_sun = floor(sun_delta * 188.0) / 188.0;
    float sun = 1.0 - smoothstep(0.042, 0.048, length(pixel_sun));
    sky = mix(sky, Sun, sun * (cinder ? 0.34 : 0.89) * facing_sun * above);

    if (!cinder) {
        float dark = 1.0 - Solar.z;
        vec2 constellation = vec2(azimuth / 6.2831853 * 224.0, (altitude + 0.1) * 90.0);
        vec2 cell = floor(constellation);
        float seed = hash(vec2(mod(cell.x, 224.0), cell.y));
        vec2 point = fract(constellation) - vec2(0.5, 0.5);
        float star = step(0.968, seed) * (1.0 - smoothstep(0.06, 0.26, length(point)));
        float any_stars = smoothstep(0.06, 0.25, altitude) * dark * dark * (1.0 - Weather.x);
        sky += vec3(0.70, 0.84, 1.0) * star * any_stars * (0.32 + seed * 0.27);
        vec2 moon_delta = vec2(-sin(sun_angle), altitude + Solar.y * 0.78);
        float disk = 1.0 - smoothstep(0.030, 0.039, length(moon_delta));
        float shade = smoothstep(0.030, 0.042, length(moon_delta - vec2(0.017, 0.004)));
        float moon = disk * mix(0.28, 1.0, shade) * (1.0 - facing_sun) * dark * (1.0 - Weather.x);
        sky = mix(sky, vec3(0.72, 0.83, 0.98), moon);
    }

    float bands = sin(altitude * 35.0 + sin(azimuth * 2.4) * 1.0);
    vec2 drift = vec2(Time * 0.020, 0.0);
    drift += Weather.yz * (sin(Time * 0.031) * Weather.x * 0.25);
    vec2 whorl = vec2(azimuth * 9.0, altitude * 31.0) + drift;
    float clouds = noise(whorl) * 0.71 + noise(whorl * 2.4) * 0.22 + bands * 0.075;
    float cloud = smoothstep(0.53, 0.72, clouds + Weather.x * 0.18);
    float cloud_mask = smoothstep(0.04, 0.16, altitude) * (1.0 - smoothstep(0.49, 0.91, altitude));
    if (Camera.w > 1.5) {
        cloud_mask += (1.0 - smoothstep(-0.49, -0.13, altitude)) * 0.82;
    }
    vec3 cloud_tint = mix(Horizon, Sun, cinder ? 0.43 : 0.11 + 0.19 * Solar.z + 0.19 * Solar.w);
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

    #[test]
    fn camera_culls_behind_and_offscreen_chunks() {
        let eye = vec3(8.0, 20.0, 8.0);
        let projection = Mat4::perspective_rh_gl(1.2, 1.6, 0.05, 140.0)
            * Mat4::look_at_rh(eye, eye + Vec3::Z, Vec3::Y);
        let frustum = Frustum::new(projection);
        assert!(frustum.region([0, 0]));
        assert!(frustum.region([0, 2]));
        assert!(!frustum.region([0, -2]));
        assert!(!frustum.region([6, 0]));
        assert!(frustum.fixture([8, 19, 12]));
        assert!(!frustum.fixture([8, 19, 6]));
        assert!(!frustum.fixture([18, 19, 12]));
        assert!(!frustum.fixture([8, 32, 12]));
    }

    #[test]
    fn arrival_prepares_forward_terrain_on_the_near_side_of_the_seam() {
        assert_eq!(
            arrival_regions(vec3(0.5, 23.0, 0.5), Vec3::Z),
            [[0, 0], [0, 1], [-1, 0], [-1, 1]],
        );
        assert_eq!(
            arrival_regions(vec3(-0.5, 23.0, 30.5), Vec3::NEG_X),
            [[-1, 1], [-2, 1], [-1, 2], [-2, 2]],
        );
    }
}
