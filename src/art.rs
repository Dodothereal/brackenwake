use crate::world::Block;
use macroquad::prelude::*;

mod field_kit;

const TILE: usize = 32;
const GUTTER: usize = 2;
const CELL: usize = TILE + GUTTER * 2;
const LEGACY_COLUMNS: usize = 8;
const GRASS_SIDE: usize = Block::Trestle as usize + 1;
const LOG_END: usize = GRASS_SIDE + 1;
const WATER_SIDE: usize = LOG_END + 1;
const LAMP_CAP: usize = WATER_SIDE + 1;
const GATE_CAP: usize = LAMP_CAP + 1;
const CACHE_CAP: usize = GATE_CAP + 1;
const TRESTLE_TOP: usize = CACHE_CAP + 1;
const RUNWAY_SIDE: usize = TRESTLE_TOP + 1;
const RUNWAY_CAP: usize = RUNWAY_SIDE + 1;
const KILN_SIDE: usize = RUNWAY_CAP + 1;
const KILN_CAP: usize = KILN_SIDE + 1;
const GLAZE: usize = KILN_CAP + 1;
const CINDER_BRICK: usize = GLAZE + 1;
const REED_MAT: usize = CINDER_BRICK + 1;
const RIFT_PAVER: usize = REED_MAT + 1;
const CHALK_MOSAIC: usize = RIFT_PAVER + 1;
const MARBLED_BRICK: usize = CHALK_MOSAIC + 1;
const COPPER_FACET: usize = MARBLED_BRICK + 1;
// Workshop faces use the six remaining single-width slots among the legacy
// faces. A strip on the right fits Field Kit in two columns across four rows.
const PACKED_COLUMNS: usize = LEGACY_COLUMNS * 2;
const ROWS: usize = RUNWAY_SIDE.div_ceil(LEGACY_COLUMNS);
const FIELD_KIT_COLUMNS: usize = (COPPER_FACET - CINDER_BRICK).div_ceil(ROWS);
const WIDTH: usize = (PACKED_COLUMNS + FIELD_KIT_COLUMNS) * CELL;
const HEIGHT: usize = ROWS * CELL;

pub struct Atlas {
    pub texture: Texture2D,
}

impl Atlas {
    pub fn new() -> Self {
        let pixels = paint_atlas();
        let texture = Texture2D::from_rgba8(WIDTH as u16, HEIGHT as u16, &pixels);
        texture.set_filter(FilterMode::Nearest);
        Self { texture }
    }

    pub fn face_uv(block: Block, normal: [i32; 3]) -> [Vec2; 4] {
        // Nearest sampling sees the same color on either side of the tile edge.
        let TileRegion { x, y, stride } = tile_region(face_tile(block, normal[1]));
        let left = x as f32 / WIDTH as f32;
        let right = (x + TILE * stride) as f32 / WIDTH as f32;
        let top = y as f32 / HEIGHT as f32;
        let bottom = (y + TILE) as f32 / HEIGHT as f32;
        [
            vec2(left, top),
            vec2(right, top),
            vec2(right, bottom),
            vec2(left, bottom),
        ]
    }

    pub(crate) fn solid_uv() -> Vec2 {
        // A white texel at the outer corner of the unused Air cell lets the
        // colored machine details batch with the textured item payload.
        vec2(0.5 / WIDTH as f32, 0.5 / HEIGHT as f32)
    }

    pub fn icon(&self, block: Block, center: Vec2, size: f32) {
        if block == Block::Air || size <= 0.0 {
            return;
        }

        let icon_face = match block {
            Block::Grass | Block::Water | Block::Log => 1,
            _ => 0,
        };
        let TileRegion { x, y, stride } = tile_region(face_tile(block, icon_face));
        draw_texture_ex(
            &self.texture,
            center.x - size * 0.5,
            center.y - size * 0.5,
            WHITE,
            DrawTextureParams {
                dest_size: Some(Vec2::splat(size)),
                source: Some(Rect::new(
                    x as f32,
                    y as f32,
                    (TILE * stride) as f32,
                    TILE as f32,
                )),
                ..Default::default()
            },
        );
    }
}

fn face_tile(block: Block, normal_y: i32) -> usize {
    match (block, normal_y) {
        (Block::Grass, 0) => GRASS_SIDE,
        (Block::Grass, -1) => Block::Dirt as usize,
        (Block::Log, -1 | 1) => LOG_END,
        (Block::Water, 0) => WATER_SIDE,
        (Block::Lamp, -1 | 1) => LAMP_CAP,
        (Block::Gate, -1 | 1) => GATE_CAP,
        (Block::Cache, -1 | 1) => CACHE_CAP,
        (Block::Trestle, -1 | 1) => TRESTLE_TOP,
        (Block::Runway, -1 | 1) => RUNWAY_CAP,
        (Block::Kiln, -1 | 1) => KILN_CAP,
        (block, _) => base_tile(block),
    }
}

fn base_tile(block: Block) -> usize {
    match block {
        Block::Runway => RUNWAY_SIDE,
        Block::Kiln => KILN_SIDE,
        Block::Glaze => GLAZE,
        Block::CinderBrick => CINDER_BRICK,
        Block::ReedMat => REED_MAT,
        Block::RiftPaver => RIFT_PAVER,
        Block::ChalkMosaic => CHALK_MOSAIC,
        Block::MarbledBrick => MARBLED_BRICK,
        Block::CopperFacet => COPPER_FACET,
        _ => block as usize,
    }
}

struct TileRegion {
    x: usize,
    y: usize,
    stride: usize,
}

fn tile_region(tile: usize) -> TileRegion {
    let (column, row, stride) = if tile < RUNWAY_SIDE {
        (tile % LEGACY_COLUMNS * 2, tile / LEGACY_COLUMNS, 2)
    } else if tile < REED_MAT {
        let slot = tile + RUNWAY_SIDE;
        (slot % PACKED_COLUMNS, slot / PACKED_COLUMNS, 1)
    } else {
        let slot = tile - REED_MAT;
        (
            PACKED_COLUMNS + slot % FIELD_KIT_COLUMNS,
            slot / FIELD_KIT_COLUMNS,
            1,
        )
    };
    TileRegion {
        x: column * CELL + GUTTER * stride,
        y: row * CELL + GUTTER,
        stride,
    }
}

fn paint_atlas() -> Vec<u8> {
    let mut pixels = vec![0; WIDTH * HEIGHT * 4];
    let turf = turf();
    let soil = soil();
    for block in Block::ALL {
        let face = match block {
            Block::Air => continue,
            Block::Grass => turf.clone(),
            Block::Dirt => soil.clone(),
            Block::Stone => stone(),
            Block::Sand => sand(),
            Block::Water => water(true),
            Block::Log => bark(),
            Block::Leaves => canopy(),
            Block::Clay => clay(),
            Block::Basalt => basalt(false),
            Block::Ember => basalt(true),
            Block::Chalk => chalk(),
            Block::Bloom => bloom(),
            Block::Crystal => crystal(),
            Block::Boards => boards(),
            Block::Brick => brick(),
            Block::Lamp => lamp(false),
            Block::Slate => slate(),
            Block::Gate => gate(false),
            Block::Anchor => anchor(),
            Block::Cache => outpost(false, false),
            Block::Trestle => outpost(true, false),
            Block::Runway => runway(false),
            Block::Kiln => kiln_shell(false),
            Block::Glaze => blue_glaze(),
            Block::CinderBrick => cinder_brick(),
            Block::ReedMat => field_kit::reed_mat(),
            Block::RiftPaver => field_kit::rift_paver(),
            Block::ChalkMosaic => field_kit::chalk_mosaic(),
            Block::MarbledBrick => field_kit::marbled_brick(),
            Block::CopperFacet => field_kit::copper_facet(),
        };
        write_tile(&mut pixels, base_tile(block), &face);
    }
    write_tile(&mut pixels, GRASS_SIDE, &grass_bank(&turf, &soil));
    write_tile(&mut pixels, LOG_END, &endgrain());
    write_tile(&mut pixels, WATER_SIDE, &water(false));
    write_tile(&mut pixels, LAMP_CAP, &lamp(true));
    write_tile(&mut pixels, GATE_CAP, &gate(true));
    write_tile(&mut pixels, CACHE_CAP, &outpost(false, true));
    write_tile(&mut pixels, TRESTLE_TOP, &outpost(true, true));
    write_tile(&mut pixels, RUNWAY_CAP, &runway(true));
    write_tile(&mut pixels, KILN_CAP, &kiln_shell(true));
    pixels[..4].fill(255);
    pixels
}

fn write_tile(pixels: &mut [u8], tile: usize, face: &Tile) {
    let TileRegion { x, y, stride } = tile_region(tile);
    let origin_x = x - GUTTER * stride;
    let origin_y = y - GUTTER;
    for y in 0..CELL {
        for x in 0..CELL * stride {
            let px = (x / stride).saturating_sub(GUTTER).min(TILE - 1);
            let py = y.saturating_sub(GUTTER).min(TILE - 1);
            let offset = ((origin_y + y) * WIDTH + origin_x + x) * 4;
            pixels[offset..offset + 3].copy_from_slice(&face.pigment[py][px]);
            pixels[offset + 3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texel(pixels: &[u8], x: usize, y: usize) -> &[u8] {
        let offset = (y * WIDTH + x) * 4;
        &pixels[offset..offset + 4]
    }

    #[test]
    fn atlas_cells_are_disjoint_and_gutters_repeat_edge_texels() {
        let pixels = paint_atlas();
        let mut occupied = vec![false; WIDTH * HEIGHT];
        let slots: std::collections::BTreeSet<_> = Block::ALL
            .into_iter()
            .flat_map(|block| [-1, 0, 1].map(|normal_y| face_tile(block, normal_y)))
            .collect();
        assert!(slots.into_iter().eq(0..=COPPER_FACET));

        let white = Atlas::solid_uv() * vec2(WIDTH as f32, HEIGHT as f32);
        assert_eq!(texel(&pixels, white.x as usize, white.y as usize), [255; 4]);
        for tile in 0..=COPPER_FACET {
            let TileRegion { x, y, stride } = tile_region(tile);
            let cell_x = x - GUTTER * stride..x + (TILE + GUTTER) * stride;
            let cell_y = y - GUTTER..y + TILE + GUTTER;
            assert!(cell_x.end <= WIDTH && cell_y.end <= HEIGHT);
            for py in cell_y {
                for px in cell_x.clone() {
                    assert!(!std::mem::replace(&mut occupied[py * WIDTH + px], true));
                    if tile != Block::Air as usize {
                        let source_x = px.clamp(x, x + TILE * stride - 1);
                        let source_y = py.clamp(y, y + TILE - 1);
                        let actual = texel(&pixels, px, py);
                        assert_eq!(actual[3], 255);
                        assert_eq!(actual, texel(&pixels, source_x, source_y));
                    }
                }
            }
        }
    }

    #[test]
    fn building_face_uvs_sample_the_painted_icon_texels() {
        let pixels = paint_atlas();
        let size = vec2(WIDTH as f32, HEIGHT as f32);
        for (block, face) in [
            (Block::ReedMat, field_kit::reed_mat()),
            (Block::RiftPaver, field_kit::rift_paver()),
            (Block::ChalkMosaic, field_kit::chalk_mosaic()),
            (Block::MarbledBrick, field_kit::marbled_brick()),
            (Block::CopperFacet, field_kit::copper_facet()),
        ] {
            let TileRegion { x, y, stride } = tile_region(face_tile(block, 0));
            assert_eq!(stride, 1);
            let corner = vec2(x as f32, y as f32);
            let edge = TILE as f32;
            let offsets = [
                Vec2::ZERO,
                vec2(edge, 0.),
                Vec2::splat(edge),
                vec2(0., edge),
            ];
            let uv = Atlas::face_uv(block, [1, 0, 0]);
            for normal in [[0, 1, 0], [0, -1, 0]] {
                assert_eq!(uv, Atlas::face_uv(block, normal));
            }
            for (p, offset) in uv.into_iter().zip(offsets) {
                assert!((p * size - corner - offset).length() < 0.001);
            }

            // Terrain vertices carry fixed-point UVs. Sample every texel center
            // through that representation and compare against the face artwork.
            let packed = uv.map(|p| (p * 32767.0).round() / 32767.0);
            for (py, row) in face.pigment.iter().enumerate() {
                for (px, ink) in row.iter().enumerate() {
                    let t = (vec2(px as f32, py as f32) + Vec2::splat(0.5)) / TILE as f32;
                    let p = (packed[0] + (packed[2] - packed[0]) * t) * size;
                    assert_eq!(&texel(&pixels, p.x as usize, p.y as usize)[..3], ink);
                }
            }
        }
    }
}

type Ink = [u8; 3];
type Point = (f32, f32);
const PERIOD: f32 = TILE as f32;
const TAU: f32 = std::f32::consts::TAU;

#[derive(Clone)]
struct Tile {
    pigment: [[Ink; TILE]; TILE],
}

impl Tile {
    fn new(mut paint: impl FnMut(f32, f32) -> Ink) -> Self {
        Self {
            pigment: std::array::from_fn(|y| std::array::from_fn(|x| paint(x as f32, y as f32))),
        }
    }

    fn get(&self, x: i32, y: i32) -> Ink {
        self.pigment[y.rem_euclid(TILE as i32) as usize][x.rem_euclid(TILE as i32) as usize]
    }

    // Motifs crossing a tile edge continue on the opposite edge.
    fn over(&mut self, x: i32, y: i32, ink: Ink, opacity: f32) {
        let pixel = &mut self.pigment[y.rem_euclid(TILE as i32) as usize]
            [x.rem_euclid(TILE as i32) as usize];
        *pixel = mix(*pixel, ink, opacity);
    }

    fn stroke(&mut self, points: &[Point], radius: f32, ink: Ink, opacity: f32) {
        let (min_x, max_x, min_y, max_y) = bounds(points, radius);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                if points.windows(2).any(|line| {
                    point_segment_squared((x as f32, y as f32), line[0], line[1]) <= radius * radius
                }) {
                    self.over(x, y, ink, opacity);
                }
            }
        }
    }

    fn shape(&mut self, points: &[Point], ink: Ink, opacity: f32) {
        let (min_x, max_x, min_y, max_y) = bounds(points, 0.0);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let point = (x as f32 + 0.23, y as f32 + 0.23);
                let mut inside = false;
                let mut a = points[points.len() - 1];
                for &b in points {
                    if ((a.1 > point.1) != (b.1 > point.1))
                        && point.0 < (b.0 - a.0) * (point.1 - a.1) / (b.1 - a.1) + a.0
                    {
                        inside = !inside;
                    }
                    a = b;
                }
                if inside {
                    self.over(x, y, ink, opacity);
                }
            }
        }
    }
}

fn bounds(points: &[Point], margin: f32) -> (i32, i32, i32, i32) {
    let (mut left, mut top) = points[0];
    let (mut right, mut bottom) = points[0];
    for &(x, y) in &points[1..] {
        left = left.min(x);
        right = right.max(x);
        top = top.min(y);
        bottom = bottom.max(y);
    }
    (
        (left - margin).floor() as i32,
        (right + margin).ceil() as i32,
        (top - margin).floor() as i32,
        (bottom + margin).ceil() as i32,
    )
}

fn point_segment_squared(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (px, py) = (p.0 - a.0, p.1 - a.1);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy).max(f32::EPSILON)).clamp(0.0, 1.0);
    (px - t * dx).powi(2) + (py - t * dy).powi(2)
}

fn mix(a: Ink, b: Ink, t: f32) -> Ink {
    std::array::from_fn(|i| lerp(a[i] as f32, b[i] as f32, t).round() as u8)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn ramp(colors: &[Ink], value: f32) -> Ink {
    let last = colors.len() - 1;
    let position = (value.clamp(0.0, 1.0) * last as f32 * 12.0).round() / 12.0;
    let index = (position as usize).min(last - 1);
    mix(colors[index], colors[index + 1], position - index as f32)
}

fn grain(x: i32, y: i32, seed: u32) -> f32 {
    let mut bits = (x as u32).wrapping_mul(0x9e37_79b9)
        ^ (y as u32).wrapping_mul(0x85eb_ca6b)
        ^ seed.wrapping_mul(0xc2b2_ae35);
    bits ^= bits >> 16;
    bits = bits.wrapping_mul(0x7feb_352d);
    bits ^= bits >> 15;
    (bits >> 8) as f32 / 16_777_215.0
}

fn noise(x: f32, y: f32, columns: i32, rows: i32, seed: u32) -> f32 {
    let x = x * columns as f32 / PERIOD;
    let y = y * rows as f32 / PERIOD;
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (x - x.floor(), y - y.floor());
    let u = u * u * (3.0 - 2.0 * u);
    let v = v * v * (3.0 - 2.0 * v);
    let sample = |i: i32, j: i32| grain(i.rem_euclid(columns), j.rem_euclid(rows), seed);
    lerp(
        lerp(sample(i, j), sample(i + 1, j), u),
        lerp(sample(i, j + 1), sample(i + 1, j + 1), u),
        v,
    )
}

fn pigment(x: f32, y: f32, seed: u32) -> f32 {
    0.57 * noise(x, y, 4, 4, seed)
        + 0.32 * noise(x, y, 11, 9, seed + 1)
        + 0.11 * grain(x as i32, y as i32, seed + 2)
}

fn phase(coordinate: f32) -> f32 {
    coordinate * TAU / PERIOD
}

fn soil() -> Tile {
    let mut tile = Tile::new(|x, y| {
        ramp(
            &[[54, 38, 42], [86, 57, 48], [119, 82, 59], [143, 109, 76]],
            pigment(x, y, 27),
        )
    });
    for (x, y) in [
        (2., 6.),
        (11., 3.),
        (20., 8.),
        (30., 2.),
        (6., 21.),
        (18., 25.),
        (28., 19.),
        (25., 31.),
    ] {
        tile.shape(
            &[
                (x - 2., y),
                (x, y - 2.),
                (x + 2.5, y - 1.),
                (x + 3., y + 1.),
                (x, y + 2.),
            ],
            [63, 45, 48],
            0.55,
        );
        tile.stroke(&[(x - 1., y), (x + 1., y - 1.)], 0.51, [159, 119, 80], 0.64);
    }
    tile.stroke(
        &[(4., 12.), (9., 13.), (13., 17.), (17., 18.)],
        0.59,
        [149, 105, 75],
        0.45,
    );
    tile.stroke(
        &[(12., 16.), (10., 19.), (11., 22.)],
        0.55,
        [138, 98, 75],
        0.44,
    );
    tile
}

fn turf() -> Tile {
    let mut tile = Tile::new(|x, y| {
        ramp(
            &[
                [41, 63, 47],
                [65, 92, 54],
                [96, 123, 65],
                [145, 153, 82],
                [179, 173, 101],
            ],
            0.09 + 0.79 * pigment(x, y, 13),
        )
    });
    let tufts = [
        (4., 5., -1.),
        (13., 9., 1.),
        (23., 5., -1.),
        (31., 12., 1.),
        (5., 19., 1.),
        (18., 18., -1.),
        (27., 23., -1.),
        (12., 29., 1.),
        (23., 31., 1.),
        (0., 28., -1.),
    ];
    for (x, y, lean) in tufts {
        tile.stroke(
            &[(x - 2., y + 1.), (x + 1., y + 1.), (x + 3., y - 1.)],
            0.8,
            [48, 73, 51],
            0.66,
        );
        tile.stroke(
            &[(x, y), (x + lean, y - 3.), (x + lean * 3., y - 4.)],
            0.60,
            [166, 164, 83],
            0.75,
        );
        tile.stroke(
            &[(x, y), (x - lean * 2., y - 2.), (x - lean * 3., y - 2.)],
            0.55,
            [126, 145, 78],
            0.75,
        );
    }
    for (x, y) in [(7, 24), (25, 13), (11, 13), (17, 2), (30, 27)] {
        tile.over(x, y, [199, 175, 101], 0.65);
        tile.over(x + 1, y + 1, [140, 155, 87], 0.58);
    }
    tile
}

fn grass_bank(turf: &Tile, soil: &Tile) -> Tile {
    Tile::new(|x, y| {
        let rim = 7.0 + 1.6 * phase(x + 1.0).sin() + 8.0 * noise(x, 6.0, 8, 2, 22) - 3.2;
        let earth = soil.get(x as i32, y as i32);
        if y < rim {
            let grass = turf.get(x as i32, y as i32);
            mix(grass, [39, 62, 43], (y / rim).powi(2) * 0.48)
        } else if y < rim + 2.1 {
            mix(earth, [60, 67, 45], 0.57)
        } else {
            earth
        }
    })
}

fn stone() -> Tile {
    let mut tile = Tile::new(|x, y| {
        ramp(
            &[[54, 63, 66], [87, 96, 96], [120, 128, 119], [154, 152, 134]],
            pigment(x, y, 30),
        )
    });
    tile.shape(
        &[
            (1., 5.),
            (9., 2.),
            (17., 5.),
            (19., 9.),
            (12., 15.),
            (4., 13.),
        ],
        [153, 149, 125],
        0.28,
    );
    tile.shape(
        &[
            (21., 18.),
            (30., 14.),
            (37., 20.),
            (35., 25.),
            (23., 28.),
            (18., 24.),
        ],
        [129, 141, 132],
        0.52,
    );
    tile.stroke(
        &[
            (-2., 16.),
            (5., 13.),
            (12., 15.),
            (17., 11.),
            (23., 10.),
            (30., 16.),
        ],
        0.63,
        [59, 67, 70],
        0.65,
    );
    tile.stroke(
        &[(12., 16.), (15., 22.), (11., 27.), (14., 32.), (14., 34.)],
        0.65,
        [61, 69, 71],
        0.56,
    );
    tile.stroke(
        &[(5., 14.), (11., 16.), (14., 14.)],
        0.49,
        [157, 154, 137],
        0.72,
    );
    tile.stroke(
        &[(18., 10.), (23., 9.), (28., 12.)],
        0.53,
        [160, 155, 136],
        0.66,
    );
    tile.stroke(
        &[(20., 24.), (24., 26.), (29., 23.), (32., 23.)],
        0.57,
        [69, 78, 80],
        0.55,
    );
    tile
}

fn sand() -> Tile {
    Tile::new(|x, y| {
        let drift = phase(y * 3.0 + x + 2.0 * phase(x + 9.0).sin()).cos();
        let crest = drift.max(0.0).powi(7);
        let hollow = (-drift).max(0.0).powi(5);
        let value = 0.35 + pigment(x, y, 41) * 0.36 + crest * 0.16 - hollow * 0.10;
        ramp(
            &[
                [144, 106, 76],
                [185, 143, 100],
                [220, 184, 127],
                [243, 214, 162],
            ],
            value,
        )
    })
}

fn water(surface: bool) -> Tile {
    let mut tile = Tile::new(|x, y| {
        let sweep = phase(y * 3.0 + 2.2 * phase(x + y).sin()).sin() * 0.06;
        let value = 0.32 + 0.42 * pigment(x, y, 51) + sweep;
        let hue = if surface {
            [[31, 65, 84], [41, 92, 111], [57, 131, 135], [112, 172, 159]]
        } else {
            [[27, 55, 74], [36, 76, 97], [47, 105, 121], [83, 146, 149]]
        };
        ramp(&hue, value)
    });
    let glint = [134, 194, 180];
    tile.stroke(
        &[(2., 5.), (6., 5.), (11., 7.), (15., 7.)],
        0.72,
        glint,
        0.35,
    );
    tile.stroke(
        &[(17., 18.), (22., 16.4), (26., 16.7), (29., 18.)],
        0.68,
        glint,
        0.34,
    );
    tile.stroke(&[(-3., 25.), (2., 25.8), (6.7, 27.1)], 0.60, glint, 0.23);
    if surface {
        tile.stroke(
            &[(9., 6.), (12., 9.), (13., 11.), (17., 12.)],
            0.57,
            glint,
            0.24,
        );
        tile.stroke(&[(23., 0.), (26., 1.), (28., 3.)], 0.60, glint, 0.29);
        tile.stroke(&[(8., 27.7), (13., 28.5), (18., 28.)], 0.56, glint, 0.23);
        tile.stroke(&[(19., 22.), (23., 21.7), (26., 22.5)], 0.63, glint, 0.19);
    }
    tile
}

fn bark() -> Tile {
    Tile::new(|x, y| {
        let warp = 1.55 * phase(y).sin() + 1.05 * phase(2.0 * y + x).sin();
        let grain = noise(x + warp, y, 12, 3, 60);
        let split = (phase(5.0 * (x + warp)).cos().max(0.0)).powi(8);
        let knot = (((x - 23.0) * 1.1).powi(2) + ((y - 19.0) * 0.48).powi(2)).sqrt();
        let knurl = (1.0 - knot / 5.2).max(0.0) * (knot * 3.5).cos() * 0.25;
        let value = 0.23 + grain * 0.48 + 0.19 * pigment(x, y, 64) - split * 0.23 + knurl;
        ramp(
            &[
                [41, 33, 39],
                [78, 53, 47],
                [115, 77, 54],
                [159, 114, 68],
                [181, 135, 85],
            ],
            value,
        )
    })
}

fn endgrain() -> Tile {
    let mut tile = Tile::new(|x, y| {
        let cx = x - 13.5;
        let cy = y - 17.0;
        let angle = cy.atan2(cx);
        let radius = (cx * cx + (cy * 1.10).powi(2)).sqrt()
            + 0.62 * (angle * 3.0).sin()
            + 0.38 * (angle * 5.0).cos();
        let edge = x.min(y).min(31.0 - x).min(31.0 - y);
        if edge < 1.2 + 1.6 * noise(x, y, 7, 7, 71) {
            return ramp(
                &[[56, 38, 42], [94, 64, 50], [138, 102, 65]],
                pigment(x, y, 73),
            );
        }
        let growth_ring = (radius * 1.91).cos().max(0.0).powi(4);
        let value = 0.68 + 0.30 * pigment(x, y, 76) - 0.37 * growth_ring;
        ramp(
            &[[89, 49, 42], [151, 92, 52], [205, 143, 81], [232, 183, 116]],
            value,
        )
    });
    tile.stroke(
        &[(14., 17.), (18., 18.), (23., 19.), (30., 18.)],
        0.56,
        [105, 65, 47],
        0.76,
    );
    tile.stroke(
        &[(7., 27.), (9., 24.), (10., 21.)],
        0.56,
        [117, 68, 47],
        0.60,
    );
    tile
}

fn leaf(tile: &mut Tile, base: Point, tip: Point, breadth: f32, ink: Ink) {
    let delta = (tip.0 - base.0, tip.1 - base.1);
    let length = delta.0.hypot(delta.1);
    let normal = (-delta.1 / length, delta.0 / length);
    let p = |t: f32, s: f32| {
        (
            base.0 + delta.0 * t + normal.0 * s * breadth,
            base.1 + delta.1 * t + normal.1 * s * breadth,
        )
    };
    let blade = [
        base,
        p(0.35, -0.78),
        p(0.60, -0.82),
        tip,
        p(0.64, 0.8),
        p(0.34, 1.0),
    ];
    let shadow = blade.map(|(x, y)| (x + 0.9, y + 1.1));
    tile.shape(&shadow, [23, 54, 48], 0.70);
    tile.shape(&blade, ink, 0.94);
    tile.shape(
        &[base, p(0.35, -0.78), p(0.60, -0.82), tip, p(0.48, -0.08)],
        [171, 177, 104],
        0.27,
    );
    tile.stroke(
        &[p(0.17, 0.), p(0.49, -0.04), p(0.88, 0.)],
        0.50,
        [177, 183, 113],
        0.40,
    );
}

fn canopy() -> Tile {
    let mut tile = Tile::new(|x, y| {
        ramp(
            &[[25, 51, 46], [42, 75, 58], [71, 103, 65], [102, 127, 71]],
            pigment(x, y, 80),
        )
    });
    let greens = [
        [87, 117, 67],
        [65, 103, 68],
        [114, 132, 72],
        [56, 95, 70],
        [102, 125, 73],
    ];
    let stems = [
        ((-1., 9.), (5., 4.), 2.3),
        ((9., 7.), (12., -1.), 2.0),
        ((13., 11.), (21., 3.), 2.8),
        ((18., 2.), (13., -3.), 1.8),
        ((23., 11.), (29., 6.), 2.2),
        ((30., 8.), (34., 1.), 2.1),
        ((3., 20.), (0., 13.), 2.2),
        ((10., 19.), (4., 12.), 2.4),
        ((15., 22.), (23., 15.), 2.7),
        ((18., 24.), (17., 15.), 2.0),
        ((25., 20.), (31., 12.), 2.1),
        ((30., 22.), (35., 17.), 2.2),
        ((3., 32.), (9., 25.), 2.3),
        ((7., 27.), (4., 22.), 1.7),
        ((12., 33.), (18., 27.), 2.3),
        ((21., 31.), (24., 24.), 2.7),
        ((26., 31.), (31., 25.), 2.2),
    ];
    for (i, (base, tip, breadth)) in stems.into_iter().enumerate() {
        leaf(&mut tile, base, tip, breadth, greens[i % greens.len()]);
    }
    tile
}

fn clay() -> Tile {
    Tile::new(|x, y| {
        let warp = 3.2 * phase(x + 5.0).sin() + 1.3 * phase(x * 2.0).cos();
        let layers = phase(y * 4.0 + warp).sin();
        let seam = layers.max(0.0).powi(8) * 0.21;
        let fine_bed = phase(y * 8.0 + warp * 1.8).cos() * 0.065;
        let value = 0.46 + pigment(x, y, 88) * 0.31 + layers * 0.09 + fine_bed - seam;
        ramp(
            &[
                [83, 49, 56],
                [128, 69, 61],
                [169, 91, 67],
                [194, 123, 86],
                [216, 151, 111],
            ],
            value,
        )
    })
}

fn basalt(ember: bool) -> Tile {
    let peaks = [
        (1., 2.),
        (10., 5.),
        (20., 2.),
        (28., 8.),
        (4., 16.),
        (13., 18.),
        (22., 14.),
        (31., 20.),
        (6., 28.),
        (18., 28.),
        (26., 30.),
    ];
    let palette = [
        [30, 29, 39],
        [47, 42, 53],
        [66, 59, 66],
        [87, 80, 83],
        [111, 101, 98],
    ];
    let mut tile = Tile::new(|x, y| {
        let mut nearest = f32::INFINITY;
        let mut next = f32::INFINITY;
        let mut tilt = 0.0;
        for &(cx, cy) in &peaks {
            let dx = (x - cx + 16.0).rem_euclid(PERIOD) - 16.0;
            let dy = (y - cy + 16.0).rem_euclid(PERIOD) - 16.0;
            let distance = dx * dx + dy * dy * 0.57 + dx * dy * 0.17;
            if distance < nearest {
                next = nearest;
                nearest = distance;
                tilt = -dx * 0.038 - dy * 0.022 + 0.20 * grain(cx as i32, cy as i32, 90);
            } else {
                next = next.min(distance);
            }
        }
        let lip = ((next - nearest) / 18.0).min(1.0);
        let value = pigment(x, y, 91) * 0.29 + tilt + 0.30 - (1.0 - lip) * 0.23;
        ramp(&palette, value)
    });
    if ember {
        let faults: [&[Point]; 4] = [
            &[
                (-3., 9.),
                (4., 9.),
                (10., 12.),
                (15., 11.),
                (21., 6.),
                (25., 5.),
                (29., 9.),
            ],
            &[
                (10., 12.),
                (12., 17.),
                (10., 21.),
                (6., 25.),
                (8., 32.),
                (8., 34.),
            ],
            &[
                (12., 17.),
                (17., 17.),
                (21., 20.),
                (22., 26.),
                (26., 29.),
                (28., 33.),
            ],
            &[(22., 26.), (26., 23.), (31., 23.), (35., 27.)],
        ];
        for path in faults {
            tile.stroke(path, 1.75, [129, 48, 47], 0.82);
            tile.stroke(path, 0.79, [213, 80, 44], 0.97);
        }
        for path in [
            &[(8., 11.), (10., 12.), (13., 11.6)][..],
            &[(20., 19.), (21., 20.), (22., 25.)],
            &[(25., 27.8), (28., 32.)],
            &[(3., 9.), (6., 10.)],
        ] {
            tile.stroke(path, 0.55, [255, 170, 72], 0.94);
        }
        tile.over(21, 21, [255, 216, 142], 1.0);
        tile.over(10, 12, [255, 208, 122], 1.0);
    }
    tile
}

fn chalk() -> Tile {
    let mut tile = Tile::new(|x, y| {
        let fold = phase(y + x * 2.0 + 1.5 * phase(x).sin()).cos();
        let value = 0.45 + 0.43 * pigment(x, y, 102) + 0.10 * fold;
        ramp(
            &[
                [130, 125, 159],
                [171, 162, 181],
                [200, 190, 199],
                [227, 215, 208],
                [244, 231, 211],
            ],
            value,
        )
    });
    tile.shape(
        &[
            (-5., 9.),
            (5., 9.),
            (13., 6.),
            (21., 8.),
            (24., 13.),
            (15., 13.),
            (6., 16.),
            (0., 14.),
        ],
        [237, 222, 203],
        0.46,
    );
    tile.stroke(
        &[(-4., 15.), (4., 17.), (12., 14.), (18., 13.), (21., 14.)],
        0.66,
        [149, 142, 172],
        0.45,
    );
    tile.stroke(
        &[(16., 26.), (21., 23.), (25., 23.), (29., 26.), (35., 26.)],
        0.61,
        [242, 228, 213],
        0.66,
    );
    for (x, y) in [(7., 24.), (18., 2.), (27., 15.), (28., 30.)] {
        tile.stroke(
            &[(x - 1., y), (x, y + 0.8), (x + 1.5, y)],
            0.54,
            [145, 137, 161],
            0.51,
        );
        tile.over(x as i32, y as i32 - 1, [252, 235, 216], 0.72);
    }
    tile
}

fn bloom() -> Tile {
    let mut tile = canopy();
    let flower_heads = [
        (7., 7., 0.3, [233, 178, 166]),
        (23., 7., 1.3, [238, 195, 176]),
        (15., 22., 3.8, [219, 148, 151]),
        (29., 25., 0.3, [240, 179, 167]),
        (2., 30., 2.1, [225, 160, 148]),
    ];
    for (x, y, angle, blossom) in flower_heads {
        tile.stroke(
            &[(x - 2., y + 6.), (x + 1., y + 3.), (x, y)],
            0.72,
            [154, 156, 87],
            0.76,
        );
        for petal in 0..5 {
            let (s, c) = (angle + petal as f32 * TAU / 5.0).sin_cos();
            let p =
                |along: f32, across: f32| (x + c * along - s * across, y + s * along + c * across);
            let span = 3.5 + 0.9 * grain(x as i32, petal, 106);
            tile.shape(
                &[
                    p(0., 0.),
                    p(2., -1.6),
                    p(span, -1.1),
                    p(span + 0.3, 0.9),
                    p(2., 1.7),
                ],
                [122, 74, 91],
                0.87,
            );
            tile.shape(
                &[
                    p(0., 0.),
                    p(2., -1.45),
                    p(span - 0.35, -0.95),
                    p(span - 0.38, 0.82),
                    p(1.8, 1.2),
                ],
                blossom,
                0.97,
            );
            tile.stroke(
                &[p(2.6, -0.4), p(span - 0.45, -0.4)],
                0.51,
                [255, 217, 191],
                0.77,
            );
        }
        tile.over(x as i32, y as i32, [166, 103, 67], 1.0);
        tile.over(x as i32 - 1, y as i32, [242, 193, 103], 1.0);
        tile.over(x as i32, y as i32 - 1, [248, 216, 136], 1.0);
    }
    tile
}

fn crystal() -> Tile {
    let mut tile = Tile::new(|x, y| {
        ramp(
            &[[46, 40, 66], [70, 61, 93], [105, 94, 126], [143, 125, 153]],
            pigment(x, y, 113),
        )
    });
    let shards = [
        ((5., 27.), (4., 16.), 2.7),
        ((12., 24.), (8., 9.), 3.1),
        ((20., 26.), (26., 12.), 3.4),
        ((24., 14.), (28., 4.), 2.25),
        ((17., 25.), (17.5, 6.), 3.8),
        ((29., 29.), (34., 22.), 2.7),
    ];
    for (base, tip, width) in shards {
        let delta: Point = (tip.0 - base.0, tip.1 - base.1);
        let length = delta.0.hypot(delta.1);
        let normal = (-delta.1 / length, delta.0 / length);
        let p = |t: f32, s: f32| {
            (
                base.0 + delta.0 * t + normal.0 * s * width,
                base.1 + delta.1 * t + normal.1 * s * width,
            )
        };
        tile.shape(
            &[
                p(-0.15, -1.3),
                p(0.65, -1.2),
                tip,
                p(0.72, 1.3),
                p(-0.2, 1.4),
            ],
            [54, 45, 80],
            0.83,
        );
        tile.shape(
            &[
                p(0., -0.75),
                p(0.72, -0.89),
                tip,
                p(0.81, 0.92),
                p(0., 0.63),
            ],
            [131, 117, 181],
            1.0,
        );
        tile.shape(
            &[
                p(0.05, -0.64),
                p(0.73, -0.84),
                tip,
                p(0.78, -0.03),
                p(0.13, 0.05),
            ],
            [111, 175, 186],
            0.94,
        );
        tile.shape(
            &[
                p(0.14, 0.06),
                p(0.78, -0.02),
                tip,
                p(0.81, 0.91),
                p(0.42, 0.66),
            ],
            [184, 159, 218],
            0.81,
        );
        tile.stroke(
            &[p(0.41, -0.04), p(0.78, -0.03), tip],
            0.52,
            [195, 229, 221],
            0.97,
        );
        tile.stroke(&[p(0.72, -0.83), tip], 0.49, [157, 212, 210], 0.76);
    }
    for (x, y) in [(4, 6), (29, 16), (22, 30), (11, 29), (13, 4)] {
        tile.over(x, y, [172, 142, 184], 0.77);
        tile.over(x + 1, y + 1, [119, 108, 157], 0.79);
    }
    tile
}

fn boards() -> Tile {
    let mut tile = Tile::new(|x, y| {
        let plank = (y as i32 + 1) / 8;
        let edge = (y as i32 + 1) % 8;
        let seam = if edge == 0 {
            -0.41
        } else if edge == 1 {
            0.18
        } else if edge == 7 {
            -0.11
        } else {
            0.0
        };
        let warp = 0.72 * phase(x + y + plank as f32 * 4.0).sin();
        let grain = noise(x, y + warp, 4, 21, 121);
        let offset = [0.02, -0.08, 0.06, -0.03][plank as usize % 4];
        let value = 0.39 + 0.37 * grain + offset + seam;
        ramp(
            &[
                [60, 39, 43],
                [111, 69, 49],
                [157, 104, 63],
                [190, 137, 80],
                [221, 170, 107],
            ],
            value,
        )
    });
    for (x, y) in [(9., 3.), (25., 19.), (14., 27.)] {
        tile.stroke(
            &[(x - 5., y), (x - 1., y - 1.), (x + 2., y - 1.), (x + 5., y)],
            0.57,
            [112, 69, 46],
            0.74,
        );
        tile.stroke(
            &[(x - 3., y + 1.), (x + 1., y + 2.), (x + 5., y)],
            0.54,
            [206, 154, 88],
            0.74,
        );
        tile.stroke(&[(x, y), (x + 1., y)], 0.53, [94, 60, 49], 0.78);
    }
    for (x, y) in [(3, 3), (18, 11), (5, 19), (23, 27)] {
        tile.over(x, y, [78, 64, 58], 0.88);
        tile.over(x, y + 1, [169, 142, 110], 0.68);
    }
    tile
}

fn brick() -> Tile {
    Tile::new(|x, y| {
        let course = (y as i32 + 1) / 8;
        let cross = (x as i32 + (course % 2) * 8).rem_euclid(16);
        let height = (y as i32 + 1) % 8;
        let mottle = pigment(x, y, 130);
        if height == 0 || cross == 0 || (height == 7 && (cross == 1 || cross == 15)) {
            return ramp(&[[57, 48, 49], [86, 68, 61], [117, 95, 78]], mottle);
        }
        let bevelling = if height == 1 || cross == 1 {
            0.18
        } else if height == 7 || cross == 15 {
            -0.22
        } else {
            0.0
        };
        let color = grain(
            (x as i32 + (course % 2) * 8).div_euclid(16).rem_euclid(2),
            course % 4,
            137,
        );
        let value = 0.26 + 0.36 * mottle + 0.27 * color + bevelling;
        ramp(
            &[
                [88, 48, 49],
                [134, 66, 56],
                [167, 88, 67],
                [194, 112, 82],
                [221, 145, 103],
            ],
            value,
        )
    })
}

fn slate() -> Tile {
    let mut tile = Tile::new(|x, y| {
        let layer = phase(y * 6.0 + 3.0 * phase(x).sin() + 2.0 * phase(x * 2.0 + y).cos()).cos();
        let value = 0.32 + pigment(x, y, 141) * 0.44 + layer * 0.07 - layer.max(0.0).powi(7) * 0.17;
        ramp(
            &[
                [37, 46, 67],
                [63, 72, 97],
                [91, 102, 131],
                [126, 128, 150],
                [161, 151, 169],
            ],
            value,
        )
    });
    tile.shape(
        &[
            (1., 10.),
            (8., 7.),
            (17., 8.),
            (24., 12.),
            (22., 15.),
            (12., 13.),
            (4., 16.),
        ],
        [146, 151, 174],
        0.30,
    );
    tile.stroke(
        &[(4., 20.), (12., 21.), (21., 18.), (25., 19.5)],
        0.57,
        [41, 52, 74],
        0.50,
    );
    tile.stroke(
        &[(7., 21.), (12., 22.), (18., 20.), (20., 19.)],
        0.50,
        [145, 146, 169],
        0.51,
    );
    tile.stroke(
        &[(13., 25.), (16., 27.), (22., 26.), (26., 28.)],
        0.51,
        [144, 145, 168],
        0.44,
    );
    tile.stroke(&[(-4., 5.), (2., 4.), (8., 5.)], 0.55, [47, 59, 81], 0.38);
    tile.stroke(
        &[(25., 11.), (28., 12.), (32., 12.)],
        0.52,
        [153, 150, 173],
        0.35,
    );
    tile
}

fn lamp(cap: bool) -> Tile {
    let mut tile = Tile::new(|x, y| {
        let (u, v) = ((x - 15.5).abs(), (y - 15.5).abs());
        let rim = u.max(v).max((u + v) * 0.69);
        let pane = if cap { 7.7 } else { 11.4 };
        let flecks = pigment(x, y, 150);
        if rim < pane {
            let light = 1.0 - (u * u + (v * 0.76).powi(2)).sqrt() / 15.0;
            let value = 0.23 + light * 0.60 + flecks * 0.20;
            ramp(
                &[
                    [158, 66, 43],
                    [226, 120, 55],
                    [251, 174, 76],
                    [255, 217, 121],
                    [255, 244, 183],
                ],
                value,
            )
        } else {
            let bevel = if rim < pane + 1.4 {
                -0.26
            } else if rim < pane + 2.5 {
                0.19
            } else {
                0.0
            };
            let value = 0.32 + flecks * 0.36 + bevel - (x + y - 31.0) * 0.004;
            ramp(
                &[
                    [58, 38, 45],
                    [96, 59, 49],
                    [145, 92, 54],
                    [187, 131, 69],
                    [210, 165, 100],
                ],
                value,
            )
        }
    });
    let dark = [70, 48, 46];
    let glint = [224, 172, 97];
    if cap {
        tile.stroke(&[(4., 15.5), (27., 15.5)], 1.49, dark, 0.93);
        tile.stroke(&[(15.5, 4.), (15.5, 27.)], 1.49, dark, 0.93);
        tile.stroke(&[(5., 15.), (26., 15.)], 0.54, glint, 0.79);
        tile.stroke(&[(15., 5.), (15., 26.)], 0.54, glint, 0.79);
    } else {
        for x in [9., 22.] {
            tile.stroke(
                &[(x, 5.), (x, 9.), (15.5, 15.5), (x, 22.), (x, 26.)],
                0.85,
                dark,
                0.89,
            );
            tile.stroke(
                &[(x - 1., 6.), (x - 1., 9.), (14.5, 15.5)],
                0.51,
                glint,
                0.62,
            );
        }
        tile.shape(
            &[(15.5, 12.), (19., 15.5), (15.5, 19.), (12., 15.5)],
            dark,
            0.96,
        );
        tile.shape(
            &[(15.5, 13.5), (17.8, 15.5), (15.5, 17.8), (13.5, 15.5)],
            [254, 226, 150],
            1.0,
        );
    }
    for (x, y) in [(3, 4), (28, 4), (3, 27), (28, 27)] {
        tile.over(x, y, glint, 1.0);
        tile.over(x + 1, y + 1, dark, 0.94);
    }
    tile
}

fn outpost(work: bool, top: bool) -> Tile {
    let mut tile = boards();
    let brown = [58, 39, 29];
    let amber = [204, 163, 98];
    let jade = [57, 112, 104];
    let grey = [82, 102, 106];
    for edge in [2., 29.] {
        tile.stroke(&[(edge, 0.), (edge, 31.)], 1.15, brown, 0.88);
        tile.stroke(&[(0., edge), (31., edge)], 1.15, brown, 0.88);
        for other in [3., 28.] {
            tile.stroke(&[(edge, other), (edge, other + 0.16)], 1.45, amber, 0.93);
        }
    }
    if work && top {
        tile.stroke(&[(6., 24.), (25., 7.)], 6.0, jade, 0.86);
        tile.stroke(&[(9., 25.), (24., 11.)], 0.82, amber, 0.83);
        for k in 0..5 {
            let x = 11. + k as f32 * 2.8;
            let y = 23. - k as f32 * 2.4;
            tile.stroke(&[(x - 1., y - 2.), (x + 1., y + 0.3)], 0.45, amber, 0.88);
        }
    } else if work {
        for y in [7., 23.] {
            tile.stroke(&[(1., y), (30., y)], 2.05, grey, 0.73);
        }
        tile.stroke(&[(8., 26.), (23., 9.)], 2.28, brown, 0.87);
    } else {
        for x in [9., 23.] {
            tile.stroke(&[(x, 2.), (x, 29.)], 1.45, jade, 0.92);
            tile.stroke(&[(x + 0.6, 3.), (x + 0.6, 28.)], 0.52, amber, 0.54);
        }
        if !top {
            tile.stroke(&[(4., 10.), (28., 10.)], 0.78, brown, 0.90);
            tile.stroke(&[(16., 11.6), (16., 12.5)], 3.3, amber, 0.92);
            tile.stroke(&[(16., 11.4), (16., 13.1)], 0.82, brown, 1.0);
        }
    }
    tile
}

fn runway(cap: bool) -> Tile {
    let copper = [[53, 38, 42], [113, 64, 51], [169, 99, 62], [222, 155, 91]];
    let enamel = [[24, 37, 45], [38, 61, 65], [58, 95, 92], [106, 143, 125]];
    let mut tile = Tile::new(|x, y| {
        let edge = if cap {
            x.min(y).min(31.0 - x).min(31.0 - y)
        } else {
            y.min(31.0 - y)
        };
        let hammer = pigment(x, y, 179);
        match edge as i32 {
            0 => ramp(&copper, 0.18 + hammer * 0.30),
            1 => ramp(&copper, 0.74 + hammer * 0.25),
            2..=4 => ramp(&copper, 0.37 + hammer * 0.43),
            5 => ramp(&copper, 0.10 + hammer * 0.15),
            _ => ramp(&enamel, 0.20 + hammer * 0.47),
        }
    });
    let dark = [33, 40, 45];
    let brass = [214, 159, 92];
    if cap {
        // The cap is quarter-turn symmetric. The raised track gives it a direction.
        let octagon = [
            (7., 11.),
            (11., 7.),
            (20., 7.),
            (24., 11.),
            (24., 20.),
            (20., 24.),
            (11., 24.),
            (7., 20.),
        ];
        tile.shape(&octagon, dark, 0.85);
        for (x, y, dx, dy) in [
            (7., 7., 3., 0.),
            (24., 7., 0., 3.),
            (24., 24., -3., 0.),
            (7., 24., 0., -3.),
        ] {
            tile.stroke(&[(x, y), (x + dx, y + dy)], 0.52, [107, 151, 129], 0.82);
        }
    } else {
        for (x, lean) in [(5., 1.), (26., -1.)] {
            let brace = [
                (x, 6.),
                (x + lean * 6., 13.),
                (x + lean * 6., 18.),
                (x, 25.),
            ];
            tile.stroke(&brace, 2.2, dark, 0.96);
            tile.stroke(&brace, 1.15, [156, 95, 64], 0.91);
            tile.stroke(&brace[..2], 0.58, brass, 0.85);
        }
        for y in [12., 15., 18.] {
            tile.stroke(&[(13., y), (18., y)], 0.62, dark, 1.0);
            tile.over(13, y as i32 + 1, [113, 160, 139], 0.77);
        }
    }
    let fasteners = if cap { [3, 28] } else { [8, 23] };
    for x in fasteners {
        for y in [3, 28] {
            tile.over(x + 1, y + 1, [61, 38, 41], 0.95);
            tile.over(x, y, brass, 0.94);
        }
    }
    tile
}

fn kiln_shell(cap: bool) -> Tile {
    let fireclay = [
        [65, 45, 50],
        [125, 78, 64],
        [176, 120, 87],
        [218, 172, 119],
        [239, 203, 151],
    ];
    let teal = [[30, 45, 49], [44, 75, 74], [68, 109, 101], [118, 151, 127]];
    let mut tile = Tile::new(|x, y| {
        let flecks = pigment(x, y, 193);
        let (u, v) = ((x - 15.5).abs(), (y - 15.5).abs());
        let ring = u.max(v).max((u + v) * 0.70);
        if cap {
            let (palette, value) = match ring as i32 {
                0..=3 => (&fireclay[..], 0.55),
                4..=6 => (&teal[..], 0.08),
                7 => (&fireclay[..], 0.25),
                8 => (&fireclay[..], 0.69),
                9..=11 => (&teal[..], 0.31),
                12 => (&fireclay[..], 0.43),
                15.. => (&fireclay[..], 0.18),
                _ => (&fireclay[..], 0.62),
            };
            return ramp(palette, value + flecks * 0.34 - (y - 15.5) * 0.005);
        }
        let edge = x.min(31.0 - x);
        match y as i32 {
            0 | 30..=31 => ramp(&fireclay, 0.19 + flecks * 0.30),
            1 | 25 => ramp(&fireclay, 0.66 + flecks * 0.32),
            3..=5 | 26..=29 => ramp(&teal, 0.25 + flecks * 0.51),
            6 | 24 => ramp(&fireclay, 0.32 + flecks * 0.33),
            _ => {
                let edge_shade = if edge < 1.0 {
                    -0.24
                } else if edge < 2.0 {
                    0.13
                } else {
                    0.0
                };
                ramp(&fireclay, 0.43 + flecks * 0.45 + edge_shade)
            }
        }
    });
    if cap {
        for &(x, y) in &[(15.5, 6.), (25., 15.5), (15.5, 25.), (6., 15.5)] {
            tile.stroke(&[(x, y), (x + 0.1, y)], 1.4, [38, 45, 48], 0.90);
            tile.over(x as i32, y as i32 + 1, [133, 163, 128], 0.86);
        }
    } else {
        for x in [4., 27.] {
            tile.stroke(&[(x, 9.), (x, 22.)], 0.67, [107, 66, 55], 0.66);
            tile.stroke(&[(x + 1., 10.), (x + 1., 21.)], 0.51, [239, 193, 139], 0.64);
        }
        tile.stroke(
            &[(8., 21.), (11., 23.), (20., 23.), (23., 21.)],
            0.61,
            [91, 63, 54],
            0.52,
        );
    }
    tile
}

fn blue_glaze() -> Tile {
    Tile::new(|x, y| {
        let (warp, weft) = (x + y + 4.0, x - y + 4.0);
        let (u, v) = (warp.rem_euclid(16.0), weft.rem_euclid(16.0));
        let crossing = ((warp / 16.0).floor() as i32 + (weft / 16.0).floor() as i32) % 2 == 0;
        let flecks = pigment(x, y, 207);
        let diagonal = match (u < 10.0, v < 10.0) {
            (true, true) => crossing,
            (true, false) => true,
            (false, true) => false,
            (false, false) => return ramp(&[[22, 38, 54], [38, 60, 75], [61, 82, 91]], flecks),
        };
        let (rib, under) = if diagonal { (u, v) } else { (v, u) };
        let enamel = if diagonal {
            [[26, 58, 85], [35, 91, 119], [63, 135, 153], [147, 195, 188]]
        } else {
            [[32, 46, 78], [47, 76, 120], [78, 115, 151], [156, 180, 191]]
        };
        let bevel = match rib as i32 {
            0 => -0.28,
            1 => 0.28,
            2 => 0.19,
            8.. => -0.22,
            _ => 0.0,
        };
        let shadow = if (10.0..12.0).contains(&under) {
            0.17
        } else {
            0.0
        };
        ramp(&enamel, 0.41 + flecks * 0.28 + bevel - shadow)
    })
}

fn cinder_brick() -> Tile {
    Tile::new(|x, y| {
        let course = (y as i32 / 8) % 4;
        let shifted = x as i32 + [0, 7, 0, 7][course as usize];
        let (u, v) = (shifted % 16, y as i32 % 8);
        let speckle = pigment(x, y, 223);
        if u == 0 || v == 0 || (v == 7 && (u == 1 || u == 15)) {
            return ramp(&[[25, 28, 34], [39, 39, 45], [57, 48, 47]], speckle);
        }
        let bevel = if v == 1 || u == 1 {
            0.24
        } else if v == 7 || u == 15 {
            -0.26
        } else {
            0.0
        };
        let patina = grain((shifted / 16) % 2, course, 227);
        let pit = grain(x as i32, y as i32, 229);
        let wear = if pit > 0.96 { 0.19 } else { -0.07 * pit };
        ramp(
            &[
                [37, 34, 41],
                [63, 48, 48],
                [95, 65, 54],
                [131, 91, 62],
                [168, 122, 76],
            ],
            0.21 + speckle * 0.33 + patina * 0.19 + bevel + wear,
        )
    })
}

fn anchor() -> Tile {
    let mut tile = gate(false);
    for line in &mut tile.pigment {
        for ink in line {
            let value = f32::from(ink[1]);
            *ink = mix(*ink, [225, 163, 87], 0.26 * (value / 255.0));
        }
    }
    let gold = [219, 167, 96];
    tile.stroke(&[(4., 25.), (4., 28.), (8., 28.)], 0.66, gold, 0.85);
    tile.stroke(&[(27., 25.), (27., 28.), (23., 28.)], 0.66, gold, 0.85);
    tile
}

fn gate(cap: bool) -> Tile {
    let mut tile = Tile::new(|x, y| {
        let edge = x.min(y).min(31.0 - x).min(31.0 - y);
        let bevel = if edge < 1.0 {
            -0.20
        } else if edge < 2.0 {
            0.27
        } else if edge < 4.0 {
            -0.10
        } else {
            0.0
        };
        let value = 0.23 + pigment(x, y, 163) * 0.49 + bevel;
        ramp(
            &[
                [31, 40, 58],
                [49, 68, 88],
                [69, 97, 113],
                [98, 125, 130],
                [129, 149, 146],
            ],
            value,
        )
    });
    let channel = [33, 47, 69];
    let jade = [109, 200, 174];
    let pale = [191, 225, 190];
    for path in [
        &[(2., 10.), (2., 5.), (5., 2.), (10., 2.)][..],
        &[(21., 29.), (26., 29.), (29., 26.), (29., 21.)],
        &[(2., 22.), (2., 26.), (5., 29.), (9., 29.)],
        &[(22., 2.), (26., 2.), (29., 5.), (29., 9.)],
    ] {
        tile.stroke(path, 0.67, jade, 0.64);
    }

    let loop_path = [
        (7., 16.),
        (7., 13.),
        (13., 7.),
        (18., 7.),
        (24., 13.),
        (24., 18.),
        (18., 24.),
        (13., 24.),
        (7., 18.),
        (7., 16.),
    ];
    tile.stroke(&loop_path, 1.63, channel, 0.91);
    tile.stroke(&loop_path, 0.63, jade, 0.96);
    if cap {
        tile.stroke(&[(5., 15.5), (26., 15.5)], 1.1, channel, 0.95);
        tile.stroke(&[(10., 15.), (21., 15.)], 0.54, pale, 0.88);
        tile.stroke(&[(15.5, 5.), (15.5, 26.)], 1.1, channel, 0.95);
        tile.stroke(&[(15., 10.), (15., 21.)], 0.54, jade, 0.86);
    } else {
        let kite = [
            (15.5, 9.),
            (19., 15.5),
            (15.5, 22.),
            (12., 15.5),
            (15.5, 9.),
        ];
        tile.shape(&kite[..4], [113, 127, 164], 0.95);
        tile.stroke(&kite, 0.65, pale, 0.91);
        tile.stroke(&[(15., 12.), (15., 19.)], 0.50, [210, 210, 190], 0.76);
        for (x, y) in [(7, 13), (13, 7), (24, 18), (18, 24), (10, 16), (21, 16)] {
            tile.over(x, y, pale, 1.0);
        }
    }
    tile
}
