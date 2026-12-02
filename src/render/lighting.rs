use crate::world::{Block, MAX_Y, MIN_Y, Pos, SIDE};

pub(super) const MAX_LIGHT: u8 = 15;
pub(super) const LIGHT_REACH: i32 = MAX_LIGHT as i32 - 1;

// MeshArea covers three chunks in each horizontal axis. A corner samples one
// voxel past the center chunk, leaving fifteen voxels of halo on every side.
const WIDTH: usize = (SIDE * 3 + 2) as usize;
const HEIGHT: usize = (MAX_Y - MIN_Y + 2) as usize;
const Z_STRIDE: usize = WIDTH * HEIGHT;
const CELLS: usize = WIDTH * Z_STRIDE;
const NEIGHBORS: [isize; 6] = [
    1,
    -1,
    HEIGHT as isize,
    -(HEIGHT as isize),
    Z_STRIDE as isize,
    -(Z_STRIDE as isize),
];
const _: () = assert!(LIGHT_REACH < SIDE - 1);

#[derive(Clone, Copy)]
pub(super) enum Emission {
    Warm(u8),
    Cool(u8),
}

pub(super) fn emission(block: Block) -> Option<Emission> {
    match block {
        Block::Lamp => Some(Emission::Warm(MAX_LIGHT)),
        Block::Ember => Some(Emission::Warm(10)),
        Block::Gate | Block::Anchor => Some(Emission::Warm(11)),
        Block::Crystal => Some(Emission::Cool(13)),
        Block::Bloom => Some(Emission::Cool(9)),
        _ => None,
    }
}

struct Levels {
    values: Vec<u8>,
    frontier: [Vec<usize>; MAX_LIGHT as usize + 1],
}

impl Levels {
    fn new() -> Self {
        Self {
            values: vec![0; CELLS],
            frontier: Default::default(),
        }
    }

    fn raise(&mut self, cell: usize, level: u8) {
        if level > self.values[cell] {
            self.values[cell] = level;
            if level > 1 {
                self.frontier[level as usize].push(cell);
            }
        }
    }

    fn cross(&mut self, cell: usize, level: u8, cost: u8) {
        if cost != 0 {
            self.raise(cell, level.saturating_sub(cost));
        }
    }

    fn spread(&mut self, cost: &[u8]) {
        // Each hop costs at least one level. Resolve strong paths first, and
        // discard weaker candidates superseded before their bucket is reached.
        for level in (2..=MAX_LIGHT).rev() {
            while let Some(cell) = self.frontier[level as usize].pop() {
                if self.values[cell] != level {
                    continue;
                }
                for step in NEIGHBORS {
                    let neighbor = (cell as isize + step) as usize;
                    self.cross(neighbor, level, cost[neighbor]);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct SkyColumn {
    first_shade: usize,
    lowest_light: usize,
}

pub(super) struct LightField {
    blocks: Vec<Block>,
    cost: Vec<u8>,
    sky_columns: Vec<SkyColumn>,
    sky: Levels,
    warm: Levels,
    cool: Levels,
}

impl LightField {
    pub(super) fn new() -> Self {
        Self {
            blocks: vec![Block::Air; CELLS],
            cost: vec![0; CELLS],
            sky_columns: vec![
                SkyColumn {
                    first_shade: 0,
                    lowest_light: HEIGHT - 1,
                };
                WIDTH * WIDTH
            ],
            sky: Levels::new(),
            warm: Levels::new(),
            cool: Levels::new(),
        }
    }

    pub(super) fn relight(&mut self, mut sample: impl FnMut(Pos) -> Block) {
        self.warm.values.fill(0);
        self.cool.values.fill(0);

        for z in -SIDE..2 * SIDE {
            for x in -SIDE..2 * SIDE {
                let base = Self::index([x, MIN_Y - 1, z]);
                let mut direct = MAX_LIGHT;
                let mut column = SkyColumn {
                    first_shade: 0,
                    lowest_light: HEIGHT - 1,
                };
                self.sky.values[base + HEIGHT - 1] = MAX_LIGHT;
                for layer in (1..HEIGHT - 1).rev() {
                    let cell = base + layer;
                    let block = sample([x, MIN_Y - 1 + layer as i32, z]);
                    let cost = transmission(block);
                    self.blocks[cell] = block;
                    self.cost[cell] = cost;
                    if cost != 1 && direct == MAX_LIGHT {
                        column.first_shade = layer;
                    }
                    direct = match cost {
                        0 => 0,
                        cost => direct.saturating_sub(cost - 1),
                    };
                    if direct != 0 {
                        column.lowest_light = layer;
                    }
                    self.sky.values[cell] = direct;
                    match emission(block) {
                        Some(Emission::Warm(level)) => self.warm.raise(cell, level),
                        Some(Emission::Cool(level)) => self.cool.raise(cell, level),
                        None => {}
                    }
                }
                self.sky_columns[base / HEIGHT] = column;
            }
        }

        // Direct sky is already solved vertically. Only column pairs where
        // direct values can differ need to seed the lateral and cave flood.
        for z in 1..WIDTH - 1 {
            for x in 1..WIDTH - 1 {
                let column = z * WIDTH + x;
                if x < WIDTH - 2 {
                    self.seed_sky(column, column + 1);
                }
                if z < WIDTH - 2 {
                    self.seed_sky(column, column + WIDTH);
                }
            }
        }
        self.sky.spread(&self.cost);
        self.warm.spread(&self.cost);
        self.cool.spread(&self.cost);
    }

    fn seed_sky(&mut self, a: usize, b: usize) {
        let first = self.sky_columns[a];
        let second = self.sky_columns[b];
        let low = first.lowest_light.min(second.lowest_light);
        let high = first.first_shade.max(second.first_shade);
        let a = a * HEIGHT;
        let b = b * HEIGHT;
        for layer in low..=high {
            let from_a = self.sky.values[a + layer];
            let from_b = self.sky.values[b + layer];
            self.sky.cross(b + layer, from_a, self.cost[b + layer]);
            self.sky.cross(a + layer, from_b, self.cost[a + layer]);
        }
    }

    #[inline]
    pub(super) fn index([x, y, z]: Pos) -> usize {
        (z + SIDE + 1) as usize * Z_STRIDE
            + (x + SIDE + 1) as usize * HEIGHT
            + (y - MIN_Y + 1) as usize
    }

    #[inline]
    pub(super) fn block(&self, cell: usize) -> Block {
        self.blocks[cell]
    }

    pub(super) fn corner(
        &self,
        face: usize,
        a: usize,
        b: usize,
        diagonal: usize,
    ) -> (f32, [u8; 3]) {
        let open_a = !self.blocks[a].opaque();
        let open_b = !self.blocks[b].opaque();
        let open_diagonal = !self.blocks[diagonal].opaque();
        let occlusion = if open_a || open_b {
            u8::from(!open_a) + u8::from(!open_b) + u8::from(!open_diagonal)
        } else {
            3
        };
        let open_diagonal = open_diagonal && (open_a || open_b);
        let ao = 1.0 - 0.125 * f32::from(occlusion);
        let divisor = (1 + u16::from(open_a) + u16::from(open_b) + u16::from(open_diagonal))
            * u16::from(MAX_LIGHT);
        let channel = |levels: &Levels| {
            let values = &levels.values;
            let sum = u16::from(values[face])
                + u16::from(values[a]) * u16::from(open_a)
                + u16::from(values[b]) * u16::from(open_b)
                + u16::from(values[diagonal]) * u16::from(open_diagonal);
            // Square the normalized levels so deep shadows and the ends of
            // pools fade gradually, with full precision near darkness.
            let intensity = f32::from(sum) / f32::from(divisor);
            (intensity * intensity * 255.0 + 0.5) as u8
        };
        (
            ao,
            [channel(&self.sky), channel(&self.warm), channel(&self.cool)],
        )
    }
}

fn transmission(block: Block) -> u8 {
    match block {
        Block::Leaves | Block::Water => 2,
        block if block.opaque() => 0,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_reaches_open_shafts_and_falls_off_under_a_roof() {
        let mut field = LightField::new();
        field.relight(|pos| match pos {
            [0, _, 0] => Block::Air,
            [_, y, _] if y > 0 => Block::Air,
            [x, -6..=-5, 0] if x > 0 => Block::Air,
            [2, 0, 3] => Block::Leaves,
            [3, 0, 3] => Block::Water,
            _ => Block::Stone,
        });
        let sky = |p| field.sky.values[LightField::index(p)];
        assert_eq!(sky([3, MAX_Y, 3]), MAX_LIGHT);
        assert_eq!(sky([0, MIN_Y, 0]), MAX_LIGHT);
        assert_eq!(sky([0, MIN_Y - 1, 0]), 0);
        assert!(sky([2, 0, 3]) < MAX_LIGHT && sky([3, 0, 3]) > 0);
        assert_eq!(sky([1, -6, 0]), 14);
        assert_eq!(sky([8, -6, 0]), 7);
        assert_eq!(sky([15, -6, 0]), 0);
    }

    #[test]
    fn a_rock_wall_stops_local_light_but_a_doorway_admits_a_fainter_pool() {
        let mut field = LightField::new();
        let mut run = |open| {
            field.relight(|pos| match pos {
                [0, 0, 0] => Block::Lamp,
                [4, 0, 0] => Block::Crystal,
                [2, 0, 2] if open => Block::Air,
                [2, _, _] => Block::Stone,
                _ => Block::Air,
            });
            let warm = |p| field.warm.values[LightField::index(p)];
            let cool = |p| field.cool.values[LightField::index(p)];
            [warm([1, 0, 0]), warm([3, 0, 0]), cool([1, 0, 0])]
        };
        assert_eq!(run(false), [14, 0, 0]);
        assert_eq!(run(true), [14, 8, 6]);
        assert_eq!(run(false), [14, 0, 0]);
    }

    #[test]
    fn corner_sampling_does_not_see_through_two_opaque_edges() {
        let mut field = LightField::new();
        field.relight(|pos| match pos {
            [0, 0, 0] | [1, 0, 1] => Block::Air,
            [1, 0, 2] => Block::Lamp,
            _ => Block::Stone,
        });
        let [face, a, b, diagonal] =
            [[0, 0, 0], [1, 0, 0], [0, 0, 1], [1, 0, 1]].map(LightField::index);
        assert_eq!(field.warm.values[diagonal], 14);
        assert_eq!(field.corner(face, a, b, diagonal), (0.625, [0; 3]));
    }
}
