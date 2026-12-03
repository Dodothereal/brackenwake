mod caves;
#[cfg(test)]
mod caves_tests;

pub use caves::{CaveRoute, cave_route, cave_walkable};

pub const SIDE: i32 = 16;
pub const MIN_Y: i32 = -24;
pub const MAX_Y: i32 = 64;
pub const GENERATOR_VERSION: u32 = 2;

pub type Pos = [i32; 3];
pub type Region = [i32; 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Realm {
    Lowlands,
    Cinderdeep,
    Skyreach,
}

impl Realm {
    pub const ALL: [Self; 3] = [Self::Lowlands, Self::Cinderdeep, Self::Skyreach];

    pub fn name(self) -> &'static str {
        match self {
            Self::Lowlands => "Lowlands",
            Self::Cinderdeep => "Cinderdeep",
            Self::Skyreach => "Skyreach",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Block {
    Air = 0,
    Grass = 1,
    Dirt = 2,
    Stone = 3,
    Sand = 4,
    Water = 5,
    Log = 6,
    Leaves = 7,
    Clay = 8,
    Basalt = 9,
    Ember = 10,
    Chalk = 11,
    Bloom = 12,
    Crystal = 13,
    Boards = 14,
    Brick = 15,
    Lamp = 16,
    Slate = 17,
    Gate = 18,
    Anchor = 19,
    Cache = 20,
    Trestle = 21,
    Runway = 22,
    Kiln = 23,
    Glaze = 24,
    CinderBrick = 25,
    ReedMat = 26,
    RiftPaver = 27,
    ChalkMosaic = 28,
    MarbledBrick = 29,
    CopperFacet = 30,
}

impl Block {
    pub const ALL: [Self; 31] = [
        Self::Air,
        Self::Grass,
        Self::Dirt,
        Self::Stone,
        Self::Sand,
        Self::Water,
        Self::Log,
        Self::Leaves,
        Self::Clay,
        Self::Basalt,
        Self::Ember,
        Self::Chalk,
        Self::Bloom,
        Self::Crystal,
        Self::Boards,
        Self::Brick,
        Self::Lamp,
        Self::Slate,
        Self::Gate,
        Self::Anchor,
        Self::Cache,
        Self::Trestle,
        Self::Runway,
        Self::Kiln,
        Self::Glaze,
        Self::CinderBrick,
        Self::ReedMat,
        Self::RiftPaver,
        Self::ChalkMosaic,
        Self::MarbledBrick,
        Self::CopperFacet,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Air => "Air",
            Self::Grass => "Grass",
            Self::Dirt => "Dirt",
            Self::Stone => "Stone",
            Self::Sand => "Sand",
            Self::Water => "Water",
            Self::Log => "Log",
            Self::Leaves => "Leaves",
            Self::Clay => "Clay",
            Self::Basalt => "Basalt",
            Self::Ember => "Ember",
            Self::Chalk => "Chalk",
            Self::Bloom => "Bloom",
            Self::Crystal => "Crystal",
            Self::Boards => "Boards",
            Self::Brick => "Brick",
            Self::Lamp => "Lamp",
            Self::Slate => "Slate",
            Self::Gate => "Waypost",
            Self::Anchor => "Camp Waypost",
            Self::Cache => "Supply Cache",
            Self::Trestle => "Outpost Trestle",
            Self::Runway => "Copper Runway",
            Self::Kiln => "Draft Kiln",
            Self::Glaze => "Blue Glaze",
            Self::CinderBrick => "Cinder Brick",
            Self::ReedMat => "Reed Mat",
            Self::RiftPaver => "Rift Paver",
            Self::ChalkMosaic => "Chalk Mosaic",
            Self::MarbledBrick => "Marbled Brick",
            Self::CopperFacet => "Copper Facet",
        }
    }

    pub fn solid(self) -> bool {
        !matches!(self, Self::Air | Self::Water | Self::Bloom)
    }

    pub fn selectable(self) -> bool {
        !matches!(self, Self::Air | Self::Water)
    }

    pub fn opaque(self) -> bool {
        self.solid() && self != Self::Leaves
    }

    pub fn is_waypost(self) -> bool {
        matches!(self, Self::Gate | Self::Anchor)
    }

    pub fn is_liquid(self) -> bool {
        self == Self::Water
    }
}

use Block::*;
type Point = [i64; 2];
pub const HEIGHT: usize = (MAX_Y - MIN_Y) as usize;
const WATER_Y: i32 = 10;

pub struct Chunk {
    blocks: Box<[Block]>,
}

impl Chunk {
    /// Reads local X/Z and world Y. Positions outside the chunk are air.
    pub fn get(&self, x: i32, y: i32, z: i32) -> Block {
        if !(0..SIDE).contains(&x) || !(0..SIDE).contains(&z) || !(MIN_Y..MAX_Y).contains(&y) {
            return Air;
        }
        self.blocks[Self::column_start(x, z) + (y - MIN_Y) as usize]
    }

    fn column_start(x: i32, z: i32) -> usize {
        (z * SIDE + x) as usize * HEIGHT
    }

    pub fn column_blocks(&self, x: i32, z: i32) -> &[Block; HEIGHT] {
        let start = Self::column_start(x, z);
        self.blocks[start..start + HEIGHT]
            .try_into()
            .expect("chunk columns have fixed height")
    }

    fn column(&mut self, x: i32, z: i32) -> &mut [Block] {
        let start = Self::column_start(x, z);
        &mut self.blocks[start..start + HEIGHT]
    }
}

pub fn region_at([x, _, z]: Pos) -> Region {
    [x.div_euclid(SIDE), z.div_euclid(SIDE)]
}

pub fn generate(seed: u64, realm: Realm, region: Region) -> Chunk {
    generate_at(seed, realm, region_origin(region), GENERATOR_VERSION)
}

/// Reconstructs base terrain for a saved generator version.
///
/// The caller must validate the save's version before generating its chunks.
/// A version other than 1 uses the current terrain.
pub fn generate_versioned(seed: u64, realm: Realm, region: Region, version: u32) -> Chunk {
    match version {
        1 => generate_at(seed, realm, region_origin(region), 1),
        _ => generate(seed, realm, region),
    }
}

fn region_origin(region: Region) -> Point {
    region.map(|coord| i64::from(coord) * i64::from(SIDE))
}

pub fn spawn(seed: u64, realm: Realm) -> Pos {
    // All three clearings use the same terrain profile as the generated column.
    let ground = match realm {
        Realm::Lowlands => lowlands(seed, [0, 0]).top,
        Realm::Cinderdeep => cinder_floor(seed, [0, 0]),
        Realm::Skyreach => {
            island_bounds(seed, START_ISLAND, [0, 0])
                .expect("the spawn clearing is inside the starting island")
                .1
        }
    };
    [0, ground + 1, 0]
}

fn generate_at(seed: u64, realm: Realm, origin: Point, version: u32) -> Chunk {
    let mut chunk = Chunk {
        blocks: vec![Air; (SIDE * SIDE) as usize * HEIGHT].into_boxed_slice(),
    };
    let legacy = version == 1;
    match realm {
        Realm::Lowlands => generate_lowlands(seed, origin, &mut chunk, legacy),
        Realm::Cinderdeep => generate_cinderdeep(seed, origin, &mut chunk, legacy),
        Realm::Skyreach => generate_skyreach(seed, origin, &mut chunk, legacy),
    }
    if !legacy {
        caves::stamp(seed, realm, origin, &mut chunk);
    }
    chunk
}

fn hash(seed: u64, [x, z]: Point) -> u64 {
    let mut n = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (z as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
    n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    n ^ (n >> 31)
}

fn unit(bits: u64) -> f64 {
    (bits >> 40) as f64 / (1 << 24) as f64
}

fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn noise(seed: u64, [x, z]: Point, span: i64) -> f64 {
    let gx = x.div_euclid(span);
    let gz = z.div_euclid(span);
    let a = ease(x.rem_euclid(span) as f64 / span as f64);
    let b = ease(z.rem_euclid(span) as f64 / span as f64);
    let near = mix(
        unit(hash(seed, [gx, gz])),
        unit(hash(seed, [gx + 1, gz])),
        a,
    );
    let far = mix(
        unit(hash(seed, [gx, gz + 1])),
        unit(hash(seed, [gx + 1, gz + 1])),
        a,
    );
    mix(near, far, b) * 2.0 - 1.0
}

fn ellipse([x, z]: Point, [cx, cz]: Point, [rx, rz]: [f64; 2]) -> f64 {
    let dx = (x - cx) as f64 / rx;
    let dz = (z - cz) as f64 / rz;
    dx * dx + dz * dz
}

fn mound(p: Point, center: Point, radii: [f64; 2]) -> f64 {
    let slope = (1.0 - ellipse(p, center, radii)).max(0.0);
    slope * slope
}

fn in_clearing([x, z]: Point) -> bool {
    (-5..=5).contains(&x) && (-5..=5).contains(&z)
}

fn fill(column: &mut [Block], bottom: i32, top: i32, block: Block) {
    let bottom = bottom.max(MIN_Y);
    let top = top.min(MAX_Y - 1);
    if bottom <= top {
        column[(bottom - MIN_Y) as usize..=(top - MIN_Y) as usize].fill(block);
    }
}

fn paint_columns(chunk: &mut Chunk, origin: Point, mut paint: impl FnMut(Point, &mut [Block])) {
    for z in 0..SIDE {
        for x in 0..SIDE {
            paint(
                [origin[0] + i64::from(x), origin[1] + i64::from(z)],
                chunk.column(x, z),
            );
        }
    }
}

fn grid(origin: Point, spacing: i64, reach: i64) -> impl Iterator<Item = Point> {
    let [x, z] = origin;
    let first_x = (x - reach).div_euclid(spacing);
    let last_x = (x + i64::from(SIDE - 1) + reach).div_euclid(spacing);
    let first_z = (z - reach).div_euclid(spacing);
    let last_z = (z + i64::from(SIDE - 1) + reach).div_euclid(spacing);
    (first_z..=last_z).flat_map(move |z| (first_x..=last_x).map(move |x| [x, z]))
}

fn near_chunk([x, z]: Point, [cx, cz]: Point, reach: i64) -> bool {
    (x - reach..x + i64::from(SIDE) + reach).contains(&cx)
        && (z - reach..z + i64::from(SIDE) + reach).contains(&cz)
}

fn jittered([x, z]: Point, spacing: i64, bits: u64) -> Point {
    [
        x * spacing + ((bits >> 8) % spacing as u64) as i64,
        z * spacing + ((bits >> 24) % spacing as u64) as i64,
    ]
}

struct Lowland {
    top: i32,
    cap: Block,
    subsoil: Block,
}

fn lowlands(seed: u64, p: Point) -> Lowland {
    let broad = noise(seed ^ 0x10, p, 83);
    let hills = noise(seed ^ 0x11, p, 31);
    let detail = noise(seed ^ 0x12, p, 9);
    let valley = noise(seed ^ 0x13, p, 68).abs();
    let river = (1.0 - valley * 6.5).max(0.0);
    let wild = 17.0 + broad * 13.0 + hills * 9.0 + detail * 2.6 - river * (10.0 + 5.0 * river);

    let lake_shore = ellipse(p, [0, 35], [35.0, 26.0]).sqrt();
    let lakebed = 3.5 + 7.0 * lake_shore * lake_shore + detail * 1.6;
    let country = 15.0
        + hills * 5.0
        + detail * 2.1
        + mound(p, [0, -4], [27.0, 25.0]) * 12.0
        + mound(p, [-26, 13], [14.0, 11.0]) * 11.0
        + mound(p, [-35, 38], [23.0, 44.0]) * 29.0
        + mound(p, [31, 57], [26.0, 40.0]) * 25.0
        + mound(p, [2, 77], [37.0, 28.0]) * 21.0;
    let vista = mix(
        lakebed,
        country,
        ease(((lake_shore - 0.83) / 0.45).clamp(0.0, 1.0)),
    );
    let blend = ease(mound(p, [0, 31], [135.0, 141.0]).min(0.62) / 0.62);
    let top = mix(wild, vista, blend).round().clamp(-18.0, 41.0) as i32;
    let (cap, subsoil) = if top < WATER_Y - 2 {
        (Clay, Clay)
    } else if top <= WATER_Y + 2 {
        (Sand, if hills > 0.15 { Clay } else { Sand })
    } else if top > 32 && detail + hills > 0.25 {
        (Stone, Stone)
    } else {
        (Grass, Dirt)
    };
    Lowland { top, cap, subsoil }
}

fn generate_lowlands(seed: u64, origin: Point, chunk: &mut Chunk, legacy: bool) {
    paint_columns(chunk, origin, |p, column| {
        let land = lowlands(seed, p);
        fill(column, MIN_Y, land.top, Stone);
        fill(column, land.top - 3, land.top - 1, land.subsoil);
        fill(column, land.top, land.top, land.cap);
        fill(column, land.top + 1, WATER_Y, Water);

        // Ribbon-shaped tunnels and deeper chambers use two-dimensional
        // fields for their width and elevation, then carve vertical spans.
        if legacy {
            let tunnel = noise(seed ^ 0x14, p, 29).abs();
            if tunnel < 0.22 {
                let center = -8 + (noise(seed ^ 0x15, p, 24) * 10.0).round() as i32;
                let radius = 1 + ((0.22 - tunnel) * 19.0) as i32;
                fill(
                    column,
                    (center - radius).max(MIN_Y + 2),
                    (center + radius).min(land.top - 5),
                    Air,
                );
            }
        }
        let chamber = mound(p, [-26, 13], [14.0, 10.0]);
        if chamber > 0.0 && land.top > WATER_Y {
            let opening = ellipse(p, [-21, 12], [2.5, 2.7]);
            let ceiling = if opening < 1.0 {
                land.top
            } else {
                (12 + (chamber * 8.0) as i32).min(land.top - 3)
            };
            fill(column, 12 - (chamber * 5.0) as i32, ceiling, Air);
        }
    });

    const TREES: [Point; 8] = [
        [-14, 8],
        [19, 12],
        [-28, 17],
        [30, 20],
        [-33, 39],
        [31, 47],
        [-17, 58],
        [9, 67],
    ];
    let grove = TREES.into_iter().map(|p| (p, true));
    const TREE_REACH: i64 = 14;
    let wild = grid(origin, 13, TREE_REACH).filter_map(|cell| {
        let bits = hash(seed ^ 0x16, cell);
        let p = jittered(cell, 13, bits);
        let [x, z] = p;
        let view_start = if legacy { -10 } else { -21 };
        let view = (-9..=9).contains(&x) && (view_start..22).contains(&z);
        if view
            || bits % 10 >= 5
            || TREES
                .iter()
                .any(|&center| ellipse(p, center, [7.0; 2]) < 1.0)
        {
            return None;
        }
        Some((p, false))
    });
    for (p, landmark) in grove.chain(wild) {
        if !near_chunk(origin, p, TREE_REACH) {
            continue;
        }
        let land = lowlands(seed, p);
        if land.top < WATER_Y + 2
            || (!landmark && land.cap != Grass)
            || ellipse(p, [-24, 13], [13.0, 9.0]) < 1.0
        {
            continue;
        }
        let bits = hash(seed ^ 0x17, p);
        let height =
            ((if landmark { 20 } else { 14 }) + (bits % 6) as i32).min(MAX_Y - 1 - land.top - 4);
        stamp_tree(chunk, origin, p, land.top, height, bits, landmark);
    }
}

fn stamp_tree(
    chunk: &mut Chunk,
    [ox, oz]: Point,
    [cx, cz]: Point,
    ground: i32,
    height: i32,
    bits: u64,
    landmark: bool,
) {
    let crown = ground + height;
    let (rx, rz) = if bits & 8 == 0 { (7, 5) } else { (5, 7) };
    stamp_leaves(chunk, [ox, oz], [cx, cz], crown, [rx, 4, rz], bits);
    let directions = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    for (i, [dx, dz]) in directions.into_iter().enumerate() {
        let shape = bits.rotate_left(11 * i as u32);
        let branch = 4 + (shape % 4) as i64;
        let branch_y = crown - 9 + ((shape >> 8) % 6) as i32;
        let center = [cx + dx * branch, cz + dz * branch];
        stamp_leaves(
            chunk,
            [ox, oz],
            center,
            branch_y + 3,
            [4 + (shape % 3) as i32, 3, 4 + ((shape >> 16) % 3) as i32],
            shape,
        );
        for step in 0..=branch {
            let x = cx + dx * step - ox;
            let z = cz + dz * step - oz;
            if (0..i64::from(SIDE)).contains(&x) && (0..i64::from(SIDE)).contains(&z) {
                let y = branch_y + (step * 4 / branch) as i32;
                fill(chunk.column(x as i32, z as i32), y - 1, y + 1, Log);
            }
        }
    }
    let base_radius = if landmark { 2 } else { 1 };
    for dz in -base_radius..=base_radius {
        for dx in -base_radius..=base_radius {
            let x = cx + dx - ox;
            let z = cz + dz - oz;
            if (0..i64::from(SIDE)).contains(&x)
                && (0..i64::from(SIDE)).contains(&z)
                && dx.abs() + dz.abs() <= base_radius
            {
                let top = if dx.abs() + dz.abs() < 2 {
                    crown + 1
                } else {
                    ground + 4
                };
                fill(chunk.column(x as i32, z as i32), ground + 1, top, Log);
            }
        }
    }
}

fn stamp_leaves(
    chunk: &mut Chunk,
    [ox, oz]: Point,
    [cx, cz]: Point,
    cy: i32,
    [rx, ry, rz]: [i32; 3],
    seed: u64,
) {
    let rx = i64::from(rx);
    let rz = i64::from(rz);
    for z in (cz - rz).max(oz)..=(cz + rz).min(oz + i64::from(SIDE - 1)) {
        for x in (cx - rx).max(ox)..=(cx + rx).min(ox + i64::from(SIDE - 1)) {
            if in_clearing([x, z]) {
                continue;
            }
            let d = ellipse([x, z], [cx, cz], [rx as f64, rz as f64]);
            let edge = 0.88 + 0.22 * unit(hash(seed, [x, z]));
            if d > edge {
                continue;
            }
            let rise = ((edge - d).sqrt() * f64::from(ry)) as i32;
            let column = chunk.column((x - ox) as i32, (z - oz) as i32);
            for y in (cy - rise).max(MIN_Y)..=(cy + rise).min(MAX_Y - 1) {
                let block = &mut column[(y - MIN_Y) as usize];
                if *block == Air {
                    *block = Leaves;
                }
            }
        }
    }
}

fn cinder_floor(seed: u64, p: Point) -> i32 {
    let rolls = noise(seed ^ 0x20, p, 39);
    let fractured = noise(seed ^ 0x21, p, 11);
    let wild = 7.0 + rolls * 10.0 + fractured * 3.5;
    let overlook = mound(p, [0, -6], [23.0, 29.0]);
    let near = 8.0 + overlook * 15.0 + rolls * 2.5 + fractured * 2.0;
    let blend = (mound(p, [0, 32], [90.0, 109.0]) * 2.0).min(1.0);
    (mix(wild, near, blend).round() as i32).clamp(-8, 24)
}

struct Spire {
    center: Point,
    radius: [f64; 2],
    rise: f64,
}

struct Vault {
    center: Point,
    span: f64,
    depth: f64,
    rise: f64,
    diagonal: bool,
}

impl Vault {
    fn bounds(&self, p: Point, floor: i32, fracture: f64) -> Option<(i32, i32)> {
        let x = (p[0] - self.center[0]) as f64;
        let z = (p[1] - self.center[1]) as f64;
        let (along, across) = if self.diagonal {
            (
                (x + z) * std::f64::consts::FRAC_1_SQRT_2,
                (z - x) * std::f64::consts::FRAC_1_SQRT_2,
            )
        } else {
            (x, z)
        };
        let u = (along / self.span).abs();
        let depth = (across + fracture * 2.3) / self.depth;
        if u >= 1.0 || depth.abs() >= 1.0 {
            return None;
        }
        let edge = (1.0 - depth * depth).sqrt();
        let outer = (self.rise * (1.0 - u * u).sqrt() * (0.72 + 0.28 * edge)
            + 10.0
            + fracture * 2.5) as i32;
        let inner = if u < 0.81 {
            let opening = u / 0.81;
            ((self.rise - 7.0) * (1.0 - opening * opening).sqrt() + 10.0 - edge * 3.0) as i32
        } else {
            floor + 1
        };
        let bottom = inner.max(floor + 1);
        (bottom <= outer).then_some((bottom, outer))
    }
}

fn generate_cinderdeep(seed: u64, origin: Point, chunk: &mut Chunk, legacy: bool) {
    let spires: Vec<_> = [
        Spire {
            center: [-20, 33],
            radius: [9.5, 11.0],
            rise: 41.0,
        },
        Spire {
            center: [-31, 44],
            radius: [7.0, 7.0],
            rise: 35.0,
        },
        Spire {
            center: [19, 38],
            radius: [11.0, 8.0],
            rise: 38.0,
        },
        Spire {
            center: [33, 54],
            radius: [10.0, 12.0],
            rise: 46.0,
        },
        Spire {
            center: [-8, 72],
            radius: [8.0, 12.0],
            rise: 42.0,
        },
    ]
    .into_iter()
    .chain(grid(origin, 25, 16).filter_map(|cell| {
        let bits = hash(seed ^ 0x22, cell);
        let center = jittered(cell, 25, bits);
        if bits % 8 >= 5 || ellipse(center, [1, 21], [43.0, 61.0]) < 1.0 {
            return None;
        }
        Some(Spire {
            center,
            radius: [6.0 + (bits % 5) as f64, 6.0 + ((bits >> 16) % 7) as f64],
            rise: 22.0 + ((bits >> 32) % 27) as f64,
        })
    }))
    .filter(|spire| near_chunk(origin, spire.center, 16))
    .collect();

    let vaults: Vec<_> = [
        Vault {
            center: [3, 55],
            span: 25.5,
            depth: 8.5,
            rise: 40.0,
            diagonal: false,
        },
        Vault {
            center: [-35, 75],
            span: 20.0,
            depth: 7.0,
            rise: 36.0,
            diagonal: true,
        },
    ]
    .into_iter()
    .chain(grid(origin, 62, 31).filter_map(|cell| {
        let bits = hash(seed ^ 0x23, cell);
        let center = jittered(cell, 62, bits);
        if bits % 4 >= 3 || ellipse(center, [2, 26], [72.0, 86.0]) < 1.0 {
            return None;
        }
        Some(Vault {
            center,
            span: 17.0 + (bits % 8) as f64,
            depth: 5.5 + ((bits >> 16) % 5) as f64,
            rise: 28.0 + ((bits >> 32) % 15) as f64,
            diagonal: bits & 8 == 0,
        })
    }))
    .filter(|vault| near_chunk(origin, vault.center, 31))
    .collect();

    paint_columns(chunk, origin, |p, column| {
        let floor = cinder_floor(seed, p);
        let fracture = noise(seed ^ 0x24, p, 7);
        let heat = noise(seed ^ 0x25, p, 31);
        fill(column, MIN_Y, floor, Basalt);
        fill(
            column,
            floor - 1,
            floor,
            if fracture > 0.24 { Slate } else { Basalt },
        );

        if !in_clearing(p) {
            let seams = (heat + fracture * 0.13).abs() < 0.095;
            let vent = ellipse(p, [6, 31], [22.0, 17.0]) < 1.0
                && (p[0] as f64 + 0.24 * p[1] as f64 - 7.0 + fracture * 5.0).abs() < 1.0;
            if vent || (seams && floor < 9) {
                fill(column, floor - 1, floor, Ember);
            }
            if legacy && (heat + 0.4 * fracture).abs() < 0.21 {
                let ceiling = -3 + (fracture * 4.0) as i32;
                fill(column, ceiling - 5, ceiling.min(floor - 4), Air);
            }
        }

        let mut summit = floor;
        for spire in &spires {
            let d = ellipse(p, spire.center, spire.radius).sqrt() + fracture * 0.11;
            if d < 1.0 {
                let taper = (1.0 - d.max(0.0)) * (1.0 - d.max(0.0) * 0.45);
                summit = summit.max(floor + (spire.rise * taper) as i32);
            }
        }
        let strata = (fracture * 3.0 + heat * 4.0).round() as i32;
        paint_cinder_rock(column, floor + 1, summit, strata, heat);
        for vault in &vaults {
            if let Some((bottom, top)) = vault.bounds(p, floor, fracture) {
                paint_cinder_rock(column, bottom, top, strata, heat);
            }
        }
    });
}

fn paint_cinder_rock(column: &mut [Block], bottom: i32, top: i32, strata: i32, heat: f64) {
    if bottom > top {
        return;
    }
    for y in bottom.max(MIN_Y)..=top.min(MAX_Y - 1) {
        let seam = (y + strata).rem_euclid(15);
        column[(y - MIN_Y) as usize] = match seam {
            2 if heat > -0.13 => Ember,
            1..=4 => Slate,
            _ => Basalt,
        };
    }
}

#[derive(Clone, Copy)]
struct Island {
    center: Point,
    radius: [f64; 2],
    elevation: f64,
    depth: f64,
}

const START_ISLAND: Island = Island {
    center: [0, -8],
    radius: [24.0, 19.0],
    elevation: 33.0,
    depth: 24.0,
};

fn island_bounds(seed: u64, island: Island, p: Point) -> Option<(i32, i32)> {
    let d = ellipse(p, island.center, island.radius);
    if d > 1.25 {
        return None;
    }
    let cracks = noise(seed ^ 0x31, p, 9);
    let d = (d + cracks * 0.17).max(0.0);
    if d >= 1.0 {
        return None;
    }
    let shoulder = (1.0 - d).sqrt();
    let terrace = (shoulder * 6.0).floor() * 1.25;
    let top = island.elevation + terrace - 6.0 + noise(seed ^ 0x32, p, 22) * 4.0 + cracks * 1.6;
    let depth = island.depth * (1.0 - d) * shoulder + 1.8;
    Some(((top - depth).floor() as i32, top.floor() as i32))
}

fn generate_skyreach(seed: u64, origin: Point, chunk: &mut Chunk, legacy: bool) {
    let islands: Vec<_> = [
        START_ISLAND,
        Island {
            center: [-25, 36],
            radius: [20.0, 16.0],
            elevation: 29.0,
            depth: 25.0,
        },
        Island {
            center: [22, 43],
            radius: [18.0, 22.0],
            elevation: 39.0,
            depth: 29.0,
        },
        Island {
            center: [1, 32],
            radius: [8.0, 9.0],
            elevation: 17.0,
            depth: 11.0,
        },
        Island {
            center: [-10, 78],
            radius: [23.0, 17.0],
            elevation: 44.0,
            depth: 30.0,
        },
        Island {
            center: [38, 69],
            radius: [9.0, 11.0],
            elevation: 27.0,
            depth: 15.0,
        },
        Island {
            center: [-35, 58],
            radius: [8.0, 6.0],
            elevation: 17.0,
            depth: 11.0,
        },
    ]
    .into_iter()
    .chain(grid(origin, 54, 35).filter_map(|cell| {
        let bits = hash(seed ^ 0x33, cell);
        let center = jittered(cell, 54, bits);
        if bits.is_multiple_of(12) || ellipse(center, [0, 28], [72.0, 91.0]) < 1.0 {
            return None;
        }
        Some(Island {
            center,
            radius: [14.0 + (bits % 18) as f64, 12.0 + ((bits >> 16) % 18) as f64],
            elevation: 15.0 + ((bits >> 32) % 34) as f64,
            depth: 12.0 + ((bits >> 48) % 21) as f64,
        })
    }))
    .filter(|island| near_chunk(origin, island.center, 35))
    .collect();

    paint_columns(chunk, origin, |p, column| {
        let mut surface = MIN_Y - 1;
        let mut lowest = MAX_Y;
        let mut meadow = false;
        let mut crown = None;
        for &island in &islands {
            let Some((bottom, top)) = island_bounds(seed, island, p) else {
                continue;
            };
            let strata = (noise(seed ^ 0x34, p, 29) * 4.0).round() as i32;
            for y in bottom.max(MIN_Y)..=top.min(MAX_Y - 1) {
                column[(y - MIN_Y) as usize] = match (y + strata).rem_euclid(11) {
                    0..=2 => Slate,
                    3..=4 => Stone,
                    _ => Chalk,
                };
            }
            lowest = lowest.min(bottom);
            if top > surface {
                surface = top;
                meadow = ellipse(p, island.center, island.radius) < 0.72;
                crown = Some(island.center);
            }
        }
        let Some([cx, cz]) = crown else {
            return;
        };
        if meadow {
            fill(column, surface - 1, surface - 1, Dirt);
            fill(column, surface, surface, Grass);
        }
        if in_clearing(p) {
            return;
        }
        let garden = noise(seed ^ 0x35, p, 14);
        let bits = hash(seed ^ 0x36, p);
        let cluster = ellipse(p, [cx + 4, cz + 7], [5.0, 4.0]);
        if cluster < 0.9 && (cluster < 0.18 || bits.is_multiple_of(3)) {
            let height = 1 + ((1.0 - cluster) * 4.0) as i32;
            fill(column, surface + 1, surface + height, Crystal);
        } else if meadow
            && garden > -0.20
            && bits % 9 <= 1
            && !(p[0].abs() <= 5 && (-5..=11).contains(&p[1]))
        {
            fill(column, surface + 1, surface + 1, Bloom);
        }
        if garden > 0.26 && bits.is_multiple_of(11) {
            fill(column, lowest - 2 - (bits % 3) as i32, lowest - 1, Crystal);
        }
    });
    if !legacy {
        caves::stamp_shelves(seed, origin, chunk, &islands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_kit_blocks_append_to_the_save_order_as_full_building_blocks() {
        for (id, block) in Block::ALL.into_iter().enumerate() {
            assert_eq!(block as usize, id);
        }
        for (block, id, name) in [
            (ReedMat, 26, "Reed Mat"),
            (RiftPaver, 27, "Rift Paver"),
            (ChalkMosaic, 28, "Chalk Mosaic"),
            (MarbledBrick, 29, "Marbled Brick"),
            (CopperFacet, 30, "Copper Facet"),
        ] {
            assert_eq!(block as u8, id);
            assert_eq!(block.name(), name);
            assert!(block.opaque() && block.selectable() && !block.is_waypost());
            let saved = serde_json::to_string(&block).unwrap();
            assert_eq!(saved, format!("\"{block:?}\""));
            assert_eq!(serde_json::from_str::<Block>(&saved).unwrap(), block);
        }
    }

    #[test]
    fn spawn_has_support_headroom_and_a_landmark_in_every_realm() {
        for seed in [0, 1, 42, 67_309, 3_982_131_897, u64::MAX] {
            for realm in Realm::ALL {
                let pos @ [x, y, z] = spawn(seed, realm);
                assert!((MIN_Y + 1..MAX_Y - 1).contains(&y), "{seed} {realm:?}");
                let chunk = generate(seed, realm, region_at(pos));
                let x = x.rem_euclid(SIDE);
                let z = z.rem_euclid(SIDE);
                assert!(chunk.get(x, y - 1, z).solid(), "{seed} {realm:?}");
                assert_eq!(chunk.get(x, y, z), Air, "{seed} {realm:?}");
                assert_eq!(chunk.get(x, y + 1, z), Air, "{seed} {realm:?}");

                let at = |[x, y, z]: Pos| {
                    generate(seed, realm, region_at([x, y, z])).get(
                        x.rem_euclid(SIDE),
                        y,
                        z.rem_euclid(SIDE),
                    )
                };
                match realm {
                    Realm::Lowlands => {
                        assert_eq!(at([0, WATER_Y, 35]), Water);
                        assert_eq!(at([-21, 12, 12]), Air);
                    }
                    Realm::Cinderdeep => {
                        assert_eq!(at([3, 25, 55]), Air);
                        assert!(at([3, 45, 55]).solid());
                    }
                    Realm::Skyreach => {
                        assert_eq!(chunk.get(x, MIN_Y, z), Air);
                        assert_eq!(at([0, 25, 19]), Air);
                        assert!(at([-25, 17, 36]).solid());
                    }
                }
            }
        }
    }

    #[test]
    fn generation_is_reproducible_and_seeded() {
        for realm in Realm::ALL {
            for region in [[0, 2], [-19, 22]] {
                let first = generate(67_309, realm, region);
                let different = generate(67_310, realm, region);
                let repeated = generate(67_309, realm, region);
                assert_eq!(first.blocks, repeated.blocks, "{realm:?} {region:?}");
                assert_ne!(first.blocks, different.blocks, "{realm:?} {region:?}");
            }
        }
    }

    #[test]
    fn negative_coordinates_and_chunk_seams_use_world_space() {
        assert_eq!(region_at([-1, 0, -16]), [-1, -1]);
        assert_eq!(region_at([-16, 0, -17]), [-1, -2]);
        assert_eq!(region_at([16, 0, 15]), [1, 0]);
        assert_eq!(
            region_at([i32::MIN, 0, i32::MAX]),
            [-134_217_728, 134_217_727]
        );

        for realm in Realm::ALL {
            for origin @ [ox, oz] in [[-24, -8], [-8, 40], [-40, 8], [-296, 248]] {
                let reference = generate_at(67_309, realm, origin, GENERATOR_VERSION);
                let corner = region_at([ox as i32, 0, oz as i32]);
                for dz in 0..=1 {
                    for dx in 0..=1 {
                        let region = [corner[0] + dx, corner[1] + dz];
                        let chunk = generate(67_309, realm, region);
                        for z in 0..SIDE {
                            for x in 0..SIDE {
                                let px = ox as i32 + x;
                                let pz = oz as i32 + z;
                                if region_at([px, 0, pz]) == region {
                                    let local = Chunk::column_start(
                                        px.rem_euclid(SIDE),
                                        pz.rem_euclid(SIDE),
                                    );
                                    let expected = Chunk::column_start(x, z);
                                    assert_eq!(
                                        chunk.blocks[local..local + HEIGHT],
                                        reference.blocks[expected..expected + HEIGHT],
                                        "{realm:?} at {px}, {pz}"
                                    );
                                }
                            }
                        }
                        assert_eq!(chunk.get(-1, 0, 0), Air);
                        assert_eq!(chunk.get(SIDE, 0, 0), Air);
                        assert_eq!(chunk.get(0, 0, -1), Air);
                        assert_eq!(chunk.get(0, 0, SIDE), Air);
                        assert_eq!(chunk.get(0, MIN_Y - 1, 0), Air);
                        assert_eq!(chunk.get(0, MAX_Y, 0), Air);
                    }
                }
            }
        }
    }
}
