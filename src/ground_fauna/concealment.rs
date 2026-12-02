use std::cell::Cell;

use super::{EYE_HEIGHT, Species};
use crate::player::raycast;
use crate::session::Terrain;
use crate::world::{self, Block, Pos};
use macroquad::prelude::*;

// Allow for camera bob and a change of position between simulation and draw.
const EYE_MARGIN: f32 = 0.10;
const MAX_COVER_DISTANCE: f32 = 32.0;
const MAX_BLOCKERS: usize = 6;
const MAX_LAYER_CELLS: i64 = 16;

#[derive(Clone, Copy)]
pub(super) struct View {
    eye: Vec3,
    min: Vec3,
    max: Vec3,
}

impl View {
    pub(super) fn new(previous: Vec3, player: Vec3) -> Self {
        let eye = player + Vec3::Y * EYE_HEIGHT;
        let previous_eye = previous + Vec3::Y * EYE_HEIGHT;
        Self {
            eye,
            min: previous_eye.min(eye) - Vec3::splat(EYE_MARGIN),
            max: previous_eye.max(eye) + Vec3::splat(EYE_MARGIN),
        }
    }

    pub(super) fn hides(self, terrain: &Terrain, species: Species, position: Vec3) -> bool {
        let bounds = species.bounds();
        let reach = vec3(bounds.x, 0.0, bounds.x);
        let low = position - reach;
        let high = position + reach + Vec3::Y * bounds.y;
        let ray = position + Vec3::Y * (bounds.y * 0.5) - self.eye;
        // A center ray only locates potential cover. Certify the full animated
        // envelope and its shadow against an opaque cross section of that cover.
        let tested = Cell::new(0);
        raycast(self.eye, ray, ray.length().min(MAX_COVER_DISTANCE), |pos| {
            if tested.get() == MAX_BLOCKERS || !loaded_opaque(terrain, pos) {
                return Block::Air;
            }
            tested.set(tested.get() + 1);
            if (0..3).any(|axis| self.covered_layer(terrain, low, high, pos, axis)) {
                Block::Stone
            } else {
                Block::Air
            }
        })
        .is_some()
    }

    fn covered_layer(
        self,
        terrain: &Terrain,
        low: Vec3,
        high: Vec3,
        block: Pos,
        axis: usize,
    ) -> bool {
        let plane = block[axis] as f32 + 0.5;
        let eye_clearance = 0.5 + EYE_MARGIN;
        if !((self.max[axis] + eye_clearance < plane && plane < low[axis])
            || (high[axis] < plane && plane < self.min[axis] - eye_clearance))
        {
            return false;
        }

        // Bound every projection of the two boxes onto a plane inside the
        // layer. Testing all covered cells also rules out gaps between rays.
        let mut first = 1.0_f32;
        let mut last = 0.0_f32;
        for eye in [self.min[axis], self.max[axis]] {
            for target in [low[axis], high[axis]] {
                let fraction = (plane - eye) / (target - eye);
                first = first.min(fraction);
                last = last.max(fraction);
            }
        }
        let padding = Vec3::splat(0.002);
        let start = (self.min.lerp(low, first).min(self.min.lerp(low, last)) - padding)
            .floor()
            .as_ivec3();
        let end = (self.max.lerp(high, first).max(self.max.lerp(high, last)) + padding)
            .floor()
            .as_ivec3();
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        let width = i64::from(end[u]) - i64::from(start[u]) + 1;
        let height = i64::from(end[v]) - i64::from(start[v]) + 1;
        if width > MAX_LAYER_CELLS || height > MAX_LAYER_CELLS || width * height > MAX_LAYER_CELLS {
            return false;
        }
        let mut pos = block;
        for row in start[v]..=end[v] {
            pos[v] = row;
            for column in start[u]..=end[u] {
                pos[u] = column;
                if !loaded_opaque(terrain, pos) {
                    return false;
                }
            }
        }
        true
    }
}

fn loaded_opaque(terrain: &Terrain, pos: Pos) -> bool {
    terrain.sample(pos).opaque() && terrain.chunks.contains_key(&world::region_at(pos))
}
