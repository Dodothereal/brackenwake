use std::f32::consts::{FRAC_PI_2, TAU};
use std::ops::RangeInclusive;

use macroquad::prelude::{Vec2, Vec3};

use crate::world::{Block, Pos};

const HALF_WIDTH: f64 = 0.3125;
const HEIGHT: f64 = 1.75;
const EYE_HEIGHT: f32 = 1.62;
const PITCH_LIMIT: f32 = FRAC_PI_2 - 0.01;
const MAX_STEP: f32 = 1.0 / 120.0;
const WALK_SPEED: f32 = 4.5;
const SPRINT_SPEED: f32 = 7.0;
const FLY_SPEED: f32 = 8.0;
const FLY_SPRINT_SPEED: f32 = 12.0;
const SWIM_SPEED: f32 = 2.8;
const SWIM_VERTICAL_SPEED: f32 = 3.2;
const JUMP_SPEED: f32 = 8.2;
const GRAVITY: f32 = 24.0;
const MAX_FALL_SPEED: f32 = 38.0;

pub struct Player {
    /// Center of the player's footprint at foot height.
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub flying: bool,
    pub velocity: Vec3,
}

#[derive(Default, Copy, Clone)]
pub struct Movement {
    pub forward: f32,
    pub right: f32,
    pub jump: bool,
    pub descend: bool,
    pub sprint: bool,
}

impl Player {
    pub fn new(position: Vec3) -> Self {
        Self {
            position,
            yaw: 0.0,
            pitch: 0.0,
            grounded: false,
            flying: false,
            velocity: Vec3::ZERO,
        }
    }

    pub fn eye(&self) -> Vec3 {
        self.position + Vec3::Y * EYE_HEIGHT
    }

    pub fn direction(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(sin_yaw * cos_pitch, sin_pitch, cos_yaw * cos_pitch)
    }

    /// Applies angular input in radians, with positive deltas looking right and down.
    pub fn look(&mut self, delta: Vec2) {
        if delta.is_finite() {
            self.yaw = (self.yaw - delta.x) % TAU;
            self.pitch = (self.pitch - delta.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        }
    }

    /// Advances a fixed simulation tick in seconds, splitting coarse ticks for gravity
    /// and water transitions. Limits catch-up to a quarter second per call.
    pub fn tick(&mut self, dt: f32, input: Movement, sample: impl Fn(Pos) -> Block) {
        if !dt.is_finite() || dt <= 0.0 || !self.position.is_finite() {
            return;
        }

        let dt = dt.min(0.25);
        let steps = (dt / MAX_STEP).ceil() as u32;
        let step = dt / steps as f32;
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let forward = Vec3::new(sin_yaw, 0.0, cos_yaw);
        let right = forward.cross(Vec3::Y);
        let horizontal =
            forward * movement_axis(input.forward) + right * movement_axis(input.right);
        let vertical = f32::from(u8::from(input.jump)) - f32::from(u8::from(input.descend));

        for _ in 0..steps {
            let swimming = !self.flying && self.in_water(&sample);
            let speed = match (self.flying, swimming, input.sprint) {
                (true, _, true) => FLY_SPRINT_SPEED,
                (true, _, false) => FLY_SPEED,
                (_, true, _) => SWIM_SPEED,
                (_, _, true) => SPRINT_SPEED,
                _ => WALK_SPEED,
            };

            if self.flying {
                self.velocity = (horizontal + Vec3::Y * vertical).clamp_length_max(1.0) * speed;
            } else {
                let travel = horizontal.clamp_length_max(1.0) * speed;
                self.velocity.x = travel.x;
                self.velocity.z = travel.z;
                if swimming {
                    let target = if vertical == 0.0 {
                        -0.9
                    } else {
                        vertical * SWIM_VERTICAL_SPEED
                    };
                    self.velocity.y += (target - self.velocity.y) * (1.0 - (-8.0 * step).exp());
                } else {
                    if input.jump
                        && self.velocity.y <= 0.0
                        && self.sweep_axis(1, -0.001, &sample).is_some()
                    {
                        self.velocity.y = JUMP_SPEED;
                    }
                    self.velocity.y = (self.velocity.y - GRAVITY * step).max(-MAX_FALL_SPEED);
                }
            }

            self.move_axis(0, step, &sample);
            self.move_axis(2, step, &sample);
            let falling = self.velocity.y < 0.0;
            let hit_vertical = self.move_axis(1, step, &sample);
            self.grounded = !self.flying && falling && hit_vertical;
        }
    }

    pub fn intersects_voxel(&self, p: Pos) -> bool {
        p.into_iter().enumerate().all(|(axis, voxel)| {
            let (min, max) = self.bounds(axis);
            let voxel = f64::from(voxel);
            min < voxel + 1.0 && max > voxel
        })
    }

    fn bounds(&self, axis: usize) -> (f64, f64) {
        let center = f64::from(self.position[axis]);
        if axis == 1 {
            (center, center + HEIGHT)
        } else {
            (center - HALF_WIDTH, center + HALF_WIDTH)
        }
    }

    fn in_water(&self, sample: &impl Fn(Pos) -> Block) -> bool {
        let x = self.position.x.floor() as i32;
        let z = self.position.z.floor() as i32;
        let feet = f64::from(self.position.y);
        occupied_voxels(feet, feet + HEIGHT * 0.5).any(|y| sample([x, y, z]).is_liquid())
    }

    fn move_axis(&mut self, axis: usize, dt: f32, sample: &impl Fn(Pos) -> Block) -> bool {
        let travel = self.velocity[axis] * dt;
        if let Some(limit) = self.sweep_axis(axis, travel, sample) {
            self.position[axis] = limit;
            self.velocity[axis] = 0.0;
            true
        } else {
            self.position[axis] += travel;
            false
        }
    }

    fn sweep_axis(&self, axis: usize, travel: f32, sample: &impl Fn(Pos) -> Block) -> Option<f32> {
        let start = self.position[axis];
        let end = start + travel;
        if end == start {
            return None;
        }

        let positive = end > start;
        let (min, max) = self.bounds(axis);
        let leading = if positive { max } else { min };
        let finish = leading + f64::from(end) - f64::from(start);
        let a = (axis + 1) % 3;
        let b = (axis + 2) % 3;
        let (min_a, max_a) = self.bounds(a);
        let (min_b, max_b) = self.bounds(b);
        let solid_layer = |layer: &i32| {
            let mut p = [0; 3];
            p[axis] = *layer;
            occupied_voxels(min_a, max_a).any(|va| {
                p[a] = va;
                occupied_voxels(min_b, max_b).any(|vb| {
                    p[b] = vb;
                    sample(p).solid()
                })
            })
        };

        // Check each leading face crossed, including contacts at the destination.
        let layer = if positive {
            (leading.floor() as i32..=finish.floor() as i32).find(solid_layer)?
        } else {
            ((finish.ceil() - 1.0) as i32..=(leading.ceil() - 1.0) as i32)
                .rev()
                .find(solid_layer)?
        };
        let face = f64::from(layer) + f64::from(u8::from(!positive));
        let limit = face - (leading - f64::from(start));
        let rounded = limit as f32;
        // Keep the stored position on the clear side even at large coordinates.
        Some(if positive && f64::from(rounded) > limit {
            rounded.next_down()
        } else if !positive && f64::from(rounded) < limit {
            rounded.next_up()
        } else {
            rounded
        })
    }
}

fn movement_axis(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn occupied_voxels(min: f64, max: f64) -> RangeInclusive<i32> {
    min.floor() as i32..=(max.ceil() - 1.0) as i32
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub block: Pos,
    /// Face neighbor on entry, or `block` if there is no representable entry face.
    pub adjacent: Pos,
    pub distance: f32,
}

/// Traces through half-open unit voxels. At a shared edge or corner, only the
/// voxel the ray enters is tested, with X, Y, Z priority for its entry face.
pub fn raycast(
    origin: Vec3,
    direction: Vec3,
    reach: f32,
    sample: impl Fn(Pos) -> Block,
) -> Option<Hit> {
    if !origin.is_finite() || !direction.is_finite() || !reach.is_finite() || reach < 0.0 {
        return None;
    }

    let origin = origin.to_array().map(f64::from);
    let direction = direction.to_array().map(f64::from);
    let length = direction.into_iter().map(|d| d * d).sum::<f64>().sqrt();
    if length == 0.0 {
        return None;
    }
    let time_limit = f64::from(reach) / length;

    let mut cell = [0; 3];
    let mut step = [0; 3];
    let mut entry_axes = [false; 3];
    for axis in 0..3 {
        let coordinate = origin[axis];
        let plane = coordinate.floor();
        step[axis] = (direction[axis] > 0.0) as i32 - (direction[axis] < 0.0) as i32;
        entry_axes[axis] = coordinate == plane && step[axis] != 0;
        let initial = plane - f64::from(u8::from(entry_axes[axis] && step[axis] < 0));
        if initial < f64::from(i32::MIN) || initial > f64::from(i32::MAX) {
            return None;
        }
        cell[axis] = initial as i32;
    }

    let mut time = 0.0;
    loop {
        if sample(cell).selectable() {
            let mut adjacent = cell;
            for axis in 0..3 {
                if entry_axes[axis]
                    && let Some(neighbor) = cell[axis].checked_sub(step[axis])
                {
                    adjacent[axis] = neighbor;
                    break;
                }
            }
            return Some(Hit {
                block: cell,
                adjacent,
                distance: (time * length) as f32,
            });
        }

        // Recompute from the original ray so exact ties stay exact after many crossings.
        let next: [f64; 3] = std::array::from_fn(|axis| {
            if step[axis] == 0 {
                return f64::INFINITY;
            }
            let plane = f64::from(cell[axis]) + f64::from(u8::from(step[axis] > 0));
            (plane - origin[axis]) / direction[axis]
        });
        time = next[0].min(next[1]).min(next[2]);
        if time > time_limit {
            return None;
        }

        for axis in 0..3 {
            entry_axes[axis] = next[axis] == time;
            if entry_axes[axis] {
                cell[axis] = cell[axis].checked_add(step[axis])?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f32 = 1.0 / 60.0;

    fn floor([_, y, _]: Pos) -> Block {
        if y == -1 { Block::Stone } else { Block::Air }
    }

    #[test]
    fn ray_measures_world_distance_and_skips_water() {
        let sample = |p: Pos| match p {
            [-2, 1, -1] => Block::Water,
            [-3, 1, -1] => Block::Bloom,
            _ => Block::Air,
        };
        let origin = Vec3::new(-0.25, 1.5, -0.5);
        let direction = -0.63 * Vec3::X;
        assert!(raycast(origin, direction, 1.74, sample).is_none());
        let hit = raycast(origin, direction, 1.75, sample).unwrap();
        assert_eq!(hit.block, [-3, 1, -1]);
        assert_eq!(hit.adjacent, [-2, 1, -1]);
        assert_eq!(hit.distance, 1.75);
    }

    #[test]
    fn ray_starts_on_directed_boundary_or_inside_a_voxel() {
        let sample = |[x, _, _]: Pos| if x == -2 { Block::Stone } else { Block::Air };
        let boundary = Vec3::new(-1.0, 0.5, 0.5);
        let hit = raycast(boundary, -Vec3::X, 0.0, sample).unwrap();
        assert_eq!(hit.block, [-2, 0, 0]);
        assert_eq!(hit.adjacent, [-1, 0, 0]);
        assert_eq!(hit.distance, 0.0);
        assert!(raycast(boundary, Vec3::X, 3.0, sample).is_none());

        let inside = boundary - 0.5 * Vec3::X;
        let hit = raycast(inside, Vec3::X, 0.0, sample).unwrap();
        assert_eq!(hit.block, [-2, 0, 0]);
        assert_eq!(hit.adjacent, hit.block);
        assert_eq!(hit.distance, 0.0);
        assert!(raycast(inside, Vec3::ZERO, 3.0, sample).is_none());
    }

    #[test]
    fn ray_corner_crossing_skips_grazed_cells_and_returns_a_face_neighbor() {
        let sample = |p: Pos| match p {
            [1, 0, 0] | [0, 0, 1] | [1, 0, 1] => Block::Stone,
            _ => Block::Air,
        };
        let hit = raycast(Vec3::splat(0.5), Vec3::X + Vec3::Z, 2.0, sample).unwrap();
        assert_eq!(hit.block, [1, 0, 1]);
        assert_eq!(hit.adjacent, [0, 0, 1]);
        assert!((hit.distance - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    }

    #[test]
    fn ray_stops_at_voxel_coordinate_limit() {
        let boundary = Vec3::new(i32::MIN as f32, 0.5, 0.5);
        assert!(raycast(boundary, -Vec3::X, 1.0, |_| Block::Air).is_none());
        let origin = Vec3::new(i32::MIN as f32 + 256.0, 0.5, 0.5);
        assert!(raycast(origin, -Vec3::X, 257.0, |_| Block::Air).is_none());
    }

    #[test]
    fn player_lands_and_slides_along_a_wall_in_negative_coordinates() {
        let sample = |[x, y, z]: Pos| {
            if x == -2 && (0..=2).contains(&y) {
                Block::Stone
            } else {
                floor([x, y, z])
            }
        };
        let mut player = Player::new(Vec3::new(-0.5, 6.0, -0.5));
        for _ in 0..60 {
            player.tick(STEP, Movement::default(), sample);
        }
        let input = Movement {
            forward: 1.0,
            right: 1.0,
            ..Movement::default()
        };
        for _ in 0..90 {
            player.tick(STEP, input, sample);
        }
        assert!(player.grounded);
        assert_eq!(player.position.y, 0.0);
        assert_eq!(player.position.x, -1.0 + HALF_WIDTH as f32);
        assert!(player.position.z > 3.0);
        assert_eq!(player.velocity.x, 0.0);
        let z = player.position.z.floor() as i32;
        assert!(!player.intersects_voxel([-2, 0, z]));
        assert!(!player.intersects_voxel([-1, -1, z]));
        assert!(player.intersects_voxel([-1, 0, z]));
    }

    #[test]
    fn jump_clears_one_voxel_and_stops_at_ceiling() {
        let mut jumper = Player::new(Vec3::new(0.5, 0.0, 0.5));
        let jump = Movement {
            jump: true,
            ..Movement::default()
        };
        jumper.tick(STEP, jump, floor);
        assert!(jumper.position.y > 0.0);
        for _ in 0..17 {
            jumper.tick(STEP, Movement::default(), floor);
        }
        assert!(jumper.position.y > 1.0);

        let low_ceiling = |p: Pos| if p[1] == 2 { Block::Stone } else { floor(p) };
        let mut player = Player::new(Vec3::new(0.5, 0.0, 0.5));
        let mut head_contact = false;
        player.tick(STEP, jump, low_ceiling);
        for _ in 0..60 {
            player.tick(MAX_STEP, Movement::default(), low_ceiling);
            assert!(!player.intersects_voxel([0, 2, 0]));
            head_contact |= player.position.y == 2.0 - HEIGHT as f32 && player.velocity.y == 0.0;
        }
        assert!(head_contact);
        assert!(player.grounded);
        assert_eq!(player.position.y, 0.0);
    }

    #[test]
    fn swept_collision_checks_intervening_voxels() {
        let mut player = Player::new(Vec3::new(0.5, 0.0, 0.5));
        player.velocity.z = 100.0;
        let wall = |p| {
            if p == [0, 0, 2] {
                Block::Stone
            } else {
                Block::Air
            }
        };
        assert!(player.move_axis(2, 0.1, &wall));
        assert_eq!(player.position.z, 2.0 - HALF_WIDTH as f32);
        assert_eq!(player.velocity.z, 0.0);
        assert!(!player.intersects_voxel([0, 0, 2]));
    }

    #[test]
    fn diagonal_movement_preserves_speed_and_uses_camera_right() {
        let mut straight = Player::new(Vec3::ZERO);
        let mut diagonal = Player::new(Vec3::ZERO);
        let input = Movement {
            forward: 1.0,
            sprint: true,
            ..Movement::default()
        };
        straight.tick(STEP, input, floor);
        diagonal.tick(
            STEP,
            Movement {
                right: 1.0,
                ..input
            },
            floor,
        );
        assert!((diagonal.position.length() - straight.position.length()).abs() < 1e-6);
        assert!((straight.velocity.length() - SPRINT_SPEED).abs() < 1e-6);
        assert!(diagonal.position.x < 0.0 && diagonal.position.z > 0.0);
    }

    #[test]
    fn fly_and_swim_use_vertical_input() {
        let mut player = Player::new(Vec3::ZERO);
        let input = Movement {
            forward: 1.0,
            right: 1.0,
            jump: true,
            ..Movement::default()
        };
        player.flying = true;
        player.tick(STEP, input, |_| Block::Air);
        assert!((player.velocity.length() - FLY_SPEED).abs() < 1e-6);
        assert!(player.position.y > 0.0 && !player.grounded);
        player.tick(STEP, Movement::default(), |_| Block::Air);
        assert_eq!(player.velocity, Vec3::ZERO);

        player.flying = false;
        player.tick(STEP, input, |_| Block::Water);
        assert!(player.velocity.y > 0.0);
        let rising = player.position.y;
        for _ in 0..10 {
            player.tick(
                STEP,
                Movement {
                    descend: true,
                    ..Movement::default()
                },
                |_| Block::Water,
            );
        }
        assert!(player.velocity.y < 0.0 && player.position.y < rising);
    }

    #[test]
    fn look_uses_camera_direction_and_clamps_pitch() {
        let mut player = Player::new(Vec3::ZERO);
        assert_eq!(player.direction(), Vec3::Z);
        player.look(Vec2::new(FRAC_PI_2, 0.0));
        assert!(player.direction().distance(-Vec3::X) < 1e-6);
        player.look(Vec2::new(0.0, -10.0));
        assert_eq!(player.pitch, PITCH_LIMIT);
        assert!(player.direction().y > 0.99);
        assert_eq!(player.eye(), Vec3::Y * EYE_HEIGHT);
    }
}
