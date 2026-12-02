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

#[test]
fn chalkglass_descent_cannot_pop_in_the_exposed_ledge_animal() {
    let game = exped(DEFAULT_SEED, Realm::Skyreach);
    let terrain = &game.terrain;
    let species = Species::Spindler;
    // Successive fixed-step feet at the RC2 boundary and the site's exposed ledge.
    let before = vec3(2.498_124_1, 24.0, -17.297_943);
    let descending = vec3(2.498_820_3, 23.994_999, -17.372_94);
    let resting = vec3(2.500_212_7, 23.0, -17.522_934);
    let local_site = Site::local(descending, terrain);
    let ledge = survey(terrain, local_site, species, 1, None, descending, None).unwrap();
    assert!(ledge.abs_diff_eq(vec3(2.115_303_5, 25.0, -20.780_518), 0.000_1));
    for feet in [before, descending] {
        assert!(visible(
            terrain,
            feet + Vec3::Y * EYE_HEIGHT,
            ledge + Vec3::Y * (species.bounds().y * 0.5)
        ));
    }
    assert!(footing(terrain, species, ledge, ledge).is_some());

    let mut walking = GroundFauna::new();
    walking.tick(STEP, game.player.position, terrain);
    for _ in 1..SURVEY_TICKS {
        walking.tick(STEP, before, terrain);
    }
    assert!(walking.site.unwrap().arrival);

    for mut wildlife in [walking, GroundFauna::new()] {
        let mut previous = before;
        for player in [descending, resting] {
            for _ in 0..=SURVEY_TICKS {
                let homes = wildlife
                    .animals
                    .map(|animal| animal.map(|active| active.home));
                wildlife.tick(STEP, player, terrain);
                assert!(!wildlife.site.unwrap().arrival);
                for (slot, animal) in wildlife.animals.iter().enumerate() {
                    let Some(animal) = animal else { continue };
                    assert!(!animal.home.abs_diff_eq(ledge, 0.000_1));
                    if homes[slot] != Some(animal.home) {
                        assert!(View::new(previous, player).hides(
                            terrain,
                            species,
                            animal.position
                        ));
                    }
                }
                previous = player;
            }
        }
    }
}

#[test]
fn visible_residents_keep_their_home_and_phase_at_horizontal_and_vertical_boundaries() {
    let game = exped(DEFAULT_SEED, Realm::Skyreach);
    let terrain = &game.terrain;
    let camp = game.player.position;
    for (inside, outside) in [
        (camp + Vec3::Y * 11.0, camp + Vec3::Y * 11.02),
        (camp + vec3(0.0, 10.0, 28.9), camp + vec3(0.0, 10.0, 29.1)),
    ] {
        let mut wildlife = GroundFauna::new();
        wildlife.tick(STEP, camp, terrain);
        for _ in 1..SURVEY_TICKS {
            wildlife.tick(STEP, inside, terrain);
        }
        let established = wildlife.animals;
        assert!(wildlife.site.unwrap().arrival);

        wildlife.tick(STEP, outside, terrain);
        assert!(!wildlife.site.unwrap().arrival);
        assert_eq!(wildlife.tick, SURVEY_TICKS + 1);
        let mut tested = 0;
        for (slot, resident) in established.iter().enumerate() {
            let resident = resident.unwrap();
            if visible(
                terrain,
                outside + Vec3::Y * EYE_HEIGHT,
                resident.position + Vec3::Y * 0.63,
            ) {
                tested += 1;
                let active = wildlife.animals[slot].unwrap();
                assert_eq!(active.site.origin, camp);
                assert_eq!(resident.home, active.home);
                assert_eq!(resident.age + STEP, active.age);
                assert!(resident.position.distance(active.position) <= STEP);
            }
        }
        assert!(
            tested > 0,
            "test observer at {outside:?} needs a view of camp"
        );
    }
}

#[test]
fn only_full_opaque_cover_conceals_the_animated_envelope() {
    let mut game = exped(DEFAULT_SEED, Realm::Skyreach);
    let species = Species::Spindler;
    let player = vec3(4.88, 52.73, 4.5);
    let target = vec3(4.88, 53.72, 8.5);
    let torso = target + Vec3::Y * 0.63;
    let eye = player + Vec3::Y * EYE_HEIGHT;
    let view = View::new(player, player);
    game.build(Hit {
        block: [0; 3],
        adjacent: [4, 54, 6],
        distance: 0.0,
    })
    .unwrap();
    assert!(!visible(&game.terrain, eye, torso));
    let animal = Animal::new(Site::arrival(&game.terrain), species, 0, target);
    let mut vertices = Vec::new();
    rig::assemble(&mut vertices, species, &animal, Vec3::ONE);
    assert!(
        vertices
            .iter()
            .any(|vertex| visible(&game.terrain, eye, vertex.position))
    );
    assert!(!view.hides(&game.terrain, species, target));

    for y in 53..=54 {
        for x in 3..=5 {
            if [x, y] != [4, 54] {
                game.build(Hit {
                    block: [0; 3],
                    adjacent: [x, y, 6],
                    distance: 0.0,
                })
                .unwrap();
            }
        }
    }
    assert!(view.hides(&game.terrain, species, target));
    game.terrain.chunks.remove(&world::region_at([4, 54, 6]));
    assert!(!view.hides(&game.terrain, species, target));
}

#[test]
fn a_hidden_local_resident_can_later_be_seen_with_the_same_home() {
    let game = exped(DEFAULT_SEED, Realm::Skyreach);
    let terrain = &game.terrain;
    let feet = vec3(2.5, 24.0, -16.5);
    let mut wildlife = GroundFauna::new();
    wildlife.tick(STEP, feet, terrain);
    let (slot, resident) = wildlife
        .animals
        .iter()
        .copied()
        .enumerate()
        .find_map(|(slot, animal)| Some((slot, animal?)))
        .expect("the local site has a hidden Spindler");
    let species = Species::Spindler;
    assert!(!resident.site.arrival);
    assert!(View::new(feet, feet).hides(terrain, species, resident.position));
    assert!(footing(terrain, species, resident.position, resident.position).is_some());

    let overlook = resident.position + Vec3::Y * 8.0;
    assert!(visible(
        terrain,
        overlook + Vec3::Y * EYE_HEIGHT,
        resident.position + Vec3::Y * 0.63
    ));
    for _ in 0..SURVEY_TICKS {
        wildlife.tick(STEP, overlook, terrain);
    }
    let revealed = wildlife.animals[slot].unwrap();
    assert_eq!(revealed.home, resident.home);
    assert!(revealed.age > resident.age);
    assert!(wildlife.site.unwrap().origin != resident.site.origin);
}
