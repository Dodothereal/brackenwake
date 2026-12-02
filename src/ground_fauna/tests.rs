use super::*;
use crate::player::Hit;
use crate::session::{DEFAULT_SEED, Expedition};

fn exped(seed: u64, realm: Realm) -> Expedition {
    let mut game = Expedition::new(seed);
    if realm != Realm::Lowlands {
        game.travel(realm);
    }
    let [rx, rz] = world::region_at(voxel(game.player.position));
    for dz in -2..=2 {
        for dx in -2..=2 {
            game.terrain.prepare([rx + dx, rz + dz]);
        }
    }
    game
}

#[test]
fn arrival_encounters_have_footing_a_clear_view_and_motion() {
    for realm in Realm::ALL {
        let game = exped(DEFAULT_SEED, realm);
        let player = game.player.position;
        let terrain = &game.terrain;
        let species = Species::of(realm);
        let positions = arrival_encounters(terrain);
        let mut wildlife = GroundFauna::new();
        wildlife.tick(STEP, player, terrain);
        let seen = wildlife
            .nearest_observation(player)
            .unwrap_or_else(|| panic!("{realm:?}"));
        assert!(positions.contains(&Some(seen.position)));
        assert_eq!(seen.state, GroundFaunaState::Forage);
        assert!(visible(terrain, game.player.eye(), seen.look_at));
        assert!(seen.position.distance(player) > SHY_DISTANCE);
        assert!(seen.position.distance(player) < 14.0);
        let start = wildlife
            .animals
            .map(|animal| animal.map(|active| active.position));
        let mut active_motion = false;
        for _ in 0..1_200 {
            wildlife.tick(STEP, player, terrain);
            for (slot, animal) in wildlife.animals.iter().enumerate() {
                let Some(animal) = animal else { continue };
                assert!(footing(terrain, species, animal.position, animal.position).is_some());
                assert!(Site::arrival(terrain).route_clear(species, animal.position));
                active_motion |= start[slot].is_some_and(|p| animal.position.distance(p) > 0.65);
            }
        }
        assert!(active_motion, "{realm:?}");
    }
}

#[test]
fn fixed_updates_match_across_delta_partitions_and_reset() {
    let game = exped(DEFAULT_SEED, Realm::Lowlands);
    let mut small = GroundFauna::new();
    let mut coarse = GroundFauna::new();
    let player = game.player.position;
    for _ in 0..480 {
        small.tick(STEP * 0.5, player, &game.terrain);
    }
    for _ in 0..80 {
        coarse.tick(STEP * 3.0, player, &game.terrain);
    }
    assert_eq!(small.tick, coarse.tick);
    for (one, other) in small.animals.iter().zip(coarse.animals) {
        assert_eq!(
            one.map(|animal| (animal.position, animal.state, animal.gait)),
            other.map(|animal| (animal.position, animal.state, animal.gait))
        );
    }
    coarse.clear();
    assert_eq!(coarse.nearest_observation(player), None);
    coarse.tick(f32::NAN, player, &game.terrain);
    assert!(coarse.nearest_observation(player).is_none());
}

#[test]
fn close_player_prompts_alert_then_safe_retreat_or_shelter() {
    for realm in Realm::ALL {
        let game = exped(DEFAULT_SEED, realm);
        let mut wildlife = GroundFauna::new();
        let origin = game.player.position;
        wildlife.tick(STEP, origin, &game.terrain);
        let initial = wildlife.nearest_observation(origin).unwrap();
        let toward_spawn = (origin - initial.position).xz().normalize();
        let player = initial.position + vec3(toward_spawn.x, 0.0, toward_spawn.y) * 2.45;
        assert!(visible(
            &game.terrain,
            player + Vec3::Y * EYE_HEIGHT,
            initial.position + Vec3::Y * 0.48
        ));
        wildlife.tick(STEP, player, &game.terrain);
        let alert = wildlife.nearest_observation(player).unwrap();
        assert_eq!(alert.state, GroundFaunaState::Alert);
        assert_eq!(alert.position, initial.position);
        for _ in 0..57 {
            wildlife.tick(STEP, player, &game.terrain);
        }
        let response = wildlife.nearest_observation(player).unwrap();
        assert!(
            matches!(
                response.state,
                GroundFaunaState::BackAway | GroundFaunaState::Shelter
            ),
            "{realm:?}: {response:?}"
        );
        assert!(response.position.distance(player) >= alert.position.distance(player) - 0.001);
    }
}

#[test]
fn support_removed_by_mining_invalidates_the_animal_before_it_can_move() {
    let mut game = exped(DEFAULT_SEED, Realm::Lowlands);
    let mut wildlife = GroundFauna::new();
    wildlife.tick(STEP, game.player.position, &game.terrain);
    let animal = wildlife.nearest_observation(game.player.position).unwrap();
    let pos = voxel(animal.position - Vec3::Y);
    game.mine(Hit {
        block: pos,
        adjacent: voxel(animal.position),
        distance: 0.0,
    })
    .unwrap();
    wildlife.tick(STEP, game.player.position, &game.terrain);
    assert!(
        wildlife
            .animals
            .iter()
            .flatten()
            .all(|other| other.position != animal.position)
    );
    game.terrain.chunks.clear();
    wildlife.tick(STEP, game.player.position, &game.terrain);
    assert_eq!(wildlife.nearest_observation(game.player.position), None);
}

#[test]
fn animated_mesh_respects_envelope_and_single_batch_budget() {
    for realm in Realm::ALL {
        let species = Species::of(realm);
        let terrain = Terrain::new(DEFAULT_SEED, realm);
        let site = Site::arrival(&terrain);
        let mut animal = Animal::new(site, species, 0, Vec3::ZERO);
        let bounds = species.bounds();
        let mut vertices = Vec::new();
        for pose in 0..16 {
            animal.feeding = f32::from(pose & 1 != 0);
            animal.alarm = f32::from(pose & 2 != 0);
            animal.cover = f32::from(pose & 4 != 0);
            animal.motion = f32::from(pose & 8 != 0);
            for index in 0..120 {
                animal.age = index as f32 * STEP * 4.0;
                animal.gait = index as f32 / 120.0;
                animal.yaw = animal.gait * TAU;
                vertices.clear();
                rig::shadow(&mut vertices, species, Vec3::ZERO);
                rig::assemble(&mut vertices, species, &animal, Vec3::ONE);
                assert!(vertices.len() > 900);
                assert!(
                    vertices.len() * SLOTS <= rig::VERTEX_BUDGET,
                    "{realm:?} {}",
                    vertices.len()
                );
                let (lowest, min) = vertices
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| a.position.y.total_cmp(&b.position.y))
                    .map(|(index, vertex)| (index, vertex.position))
                    .unwrap();
                assert!(
                    min.y >= 0.0,
                    "{realm:?}, pose {pose}: #{lowest} {min:?}, phase {}",
                    animal.gait
                );
                for vertex in &vertices {
                    let p = vertex.position;
                    assert!(
                        p.y <= bounds.y && p.xz().length() <= bounds.x,
                        "{realm:?}, pose {pose}, {p:?}, r {}",
                        p.xz().length()
                    );
                    assert!(
                        p.y >= 0.085 || p.xz().length() <= species.support_radius(),
                        "{realm:?}, pose {pose}, unsupplied foot {p:?}, r {}",
                        p.xz().length()
                    );
                }
            }
        }
    }
}
