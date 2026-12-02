use std::collections::BTreeMap;

use macroquad::prelude::{Vec3, Vec3Swizzles, vec3};

use crate::player::{Movement, Player, raycast};

use super::*;

const SEEDS: [u64; 12] = [
    0,
    1,
    42,
    67_309,
    67_310,
    3_982_131_897,
    6_718_648_963_785_841_914,
    8_784_419_118_486_803_832,
    14_975_275_441_494_820_487,
    17_990_519_825_114_394_451,
    u64::MAX - 1,
    u64::MAX,
];

struct Terrain {
    chunks: BTreeMap<Region, Chunk>,
}

impl Terrain {
    fn new(seed: u64, realm: Realm, regions: impl IntoIterator<Item = Region>) -> Self {
        Self {
            chunks: regions
                .into_iter()
                .map(|r| (r, generate(seed, realm, r)))
                .collect(),
        }
    }

    fn sample(&self, pos @ [x, y, z]: Pos) -> Block {
        self.chunks[&region_at(pos)].get(x.rem_euclid(SIDE), y, z.rem_euclid(SIDE))
    }
}

fn camp(seed: u64, realm: Realm) -> Terrain {
    Terrain::new(
        seed,
        realm,
        (-4..=0).flat_map(|z| (-2..=1).map(move |x| [x, z])),
    )
}

fn route_points(route: &CaveRoute) -> impl Iterator<Item = Pos> + '_ {
    route.approach.iter().chain(&route.waypoints[1..]).copied()
}

#[test]
fn legacy_generator_matches_the_pre_v2_chunk_fingerprints() {
    // FNV-1a fingerprints captured from the pre-v2 generator, in column order.
    let fixtures = [
        (0, [0, 0]),
        (1, [0, -1]),
        (42, [-1, -2]),
        (67_309, [-2, 0]),
        (67_309, [0, 2]),
        (67_309, [1, 3]),
        (67_310, [-19, 22]),
        (u64::MAX, [i32::MIN, i32::MAX]),
    ];
    let legacy_digests = [0xf7363797d3eeb06f, 0x3ab84ccfeb471f05, 0x7aaf0f21cc79427f];
    for (realm, expected) in Realm::ALL.into_iter().zip(legacy_digests) {
        let mut digest = 0xcbf2_9ce4_8422_2325u64;
        for (seed, region) in fixtures {
            let chunk = generate_versioned(seed, realm, region, 1);
            for &block in &chunk.blocks {
                digest = (digest ^ block as u64).wrapping_mul(0x100_0000_01b3);
            }
        }
        assert_eq!(digest, expected, "{realm:?}");
        let region = region_at(cave_route(67_309, realm).chamber);
        let current = generate(67_309, realm, region);
        assert!(current.blocks == generate_versioned(67_309, realm, region, 2).blocks);
        assert!(current.blocks != generate_versioned(67_309, realm, region, 1).blocks);
    }
}

#[test]
fn camp_routes_have_dry_steps_open_landings_and_buried_chambers() {
    let seeds = SEEDS
        .into_iter()
        .chain((0..32).map(|i| hash(0xacc5, [i, 0])));
    for seed in seeds {
        for realm in Realm::ALL {
            let realm_camp = camp(seed, realm);
            let sample = |p| realm_camp.sample(p);
            let route = cave_route(seed, realm);
            assert_eq!(route.approach[0], spawn(seed, realm));
            assert_eq!(route.approach.last(), Some(&route.entrance));
            assert_eq!(route.waypoints[0], route.entrance);
            assert_eq!(route.waypoints.last(), Some(&route.chamber));
            let [ex, ey, ez] = route.entrance;
            assert!(
                (ey..MAX_Y).all(|y| !sample([ex, y, ez]).opaque()),
                "entrance has an overhead obstruction for {seed} {realm:?}: {:?}",
                route.entrance
            );
            let [cx, cy, cz] = route.chamber;
            assert!(
                (cy + 4..cy + 16).any(|y| sample([cx, y, cz]).opaque()),
                "no chamber roof for {seed} {realm:?}: {:?}",
                route.chamber
            );
            assert!(
                (cy..cy + 4).all(|y| sample([cx, y, cz]) == Air),
                "low chamber for {seed} {realm:?}: {:?}",
                route.chamber
            );
            assert!(
                ey - cy >= if realm == Realm::Skyreach { 4 } else { 12 },
                "{seed} {realm:?}: {:?} -> {:?}",
                route.entrance,
                route.chamber
            );
            if realm == Realm::Cinderdeep {
                assert!(cy <= 0, "{seed} {realm:?} {cy}");
            }

            let points: Vec<_> = route_points(&route).collect();
            for &p @ [x, y, z] in &points {
                assert!(
                    cave_walkable(p, sample),
                    "{seed} {realm:?} {p:?} support/body: {:?}",
                    [sample([x, y - 1, z]), sample(p), sample([x, y + 1, z])]
                );
                if realm == Realm::Cinderdeep {
                    assert!(
                        !scorching(p, sample),
                        "scorching near main path for {seed}: {p:?}"
                    );
                }
            }
            for step in points.windows(2) {
                let [a, b] = [step[0], step[1]];
                assert_eq!((a[0] - b[0]).abs() + (a[2] - b[2]).abs(), 1);
                assert!((a[1] - b[1]).abs() <= 1, "{seed} {realm:?} {step:?}");
            }
        }
    }
}

fn scorching([x, y, z]: Pos, sample: impl Fn(Pos) -> Block) -> bool {
    [[0, 0], [-1, 0], [1, 0], [0, -1], [0, 1]]
        .into_iter()
        .any(|[dx, dz]| sample([x + dx, y - 1, z + dz]) == Ember)
}

fn center([x, y, z]: Pos) -> Vec3 {
    vec3(x as f32 + 0.5, y as f32, z as f32 + 0.5)
}

#[test]
fn red_sill_beacon_and_treads_are_visible_across_the_first_turn() {
    let terrain = camp(67_309, Realm::Cinderdeep);
    let sample = |p| terrain.sample(p);
    let bend_lamp = [3, 8, -24];
    assert_eq!(sample(bend_lamp), Lamp);
    assert_eq!(sample([3, 9, -24]), Glaze);
    for feet in [
        center([0, 9, -19]),
        center([0, 7, -21]),
        vec3(1.6875, 7.0, -20.5),
    ] {
        let eye = Player::new(feet).eye();
        let towards_lamp = center(bend_lamp) + Vec3::Y * 0.5 - eye;
        let hit = raycast(eye, towards_lamp, towards_lamp.length(), sample).unwrap();
        assert_eq!(hit.block, bend_lamp, "{feet:?}");
        assert!(hit.distance > 2.5, "lantern crowds the turn at {feet:?}");
    }

    // The turn is a blue landing that leads onto the lower blue tread.
    for pos @ [x, y, z] in [[0, 7, -21], [1, 7, -21], [1, 6, -22], [6, -3, -32]] {
        assert!(cave_walkable(pos, sample), "{pos:?}");
        assert_eq!(sample([x, y - 1, z]), Glaze, "{pos:?}");
    }
    let eye = Player::new(vec3(1.6875, 7.0, -20.5)).eye();
    let tread = [1, 5, -22];
    let down = center(tread) + Vec3::Y * 0.5 - eye;
    assert_eq!(
        raycast(eye, down, down.length(), sample).unwrap().block,
        tread
    );

    assert_eq!(sample([7, -1, -31]), Lamp);
    assert!(cave_walkable([13, 0, -26], sample), "shelter floor");
    assert!(sample([13, 7, -26]).opaque(), "shelter roof");
    assert_eq!(sample([2, -10, -44]), Ember, "recessed fissure");
    assert_eq!(sample([2, -9, -44]), Air);
}

fn traverse(a: Pos, b: Pos, player: &mut Player, sample: impl Fn(Pos) -> Block, realm: Realm) {
    const DT: f32 = 1.0 / 120.0;
    let goal = center(b);
    player.yaw = ((b[0] - a[0]) as f32).atan2((b[2] - a[2]) as f32);
    for tick in 0..150 {
        let travel = (player.position.xz() - goal.xz()).length();
        let jump = tick == 0 && b[1] > a[1];
        player.tick(
            DT,
            Movement {
                forward: if travel > 0.001 {
                    (travel / (4.5 * DT)).min(1.0)
                } else {
                    0.0
                },
                jump,
                ..Movement::default()
            },
            &sample,
        );
        if realm == Realm::Cinderdeep && player.grounded {
            let [x, _, z] = player.eye().floor().as_ivec3().to_array();
            let y = (player.position.y + 0.97).floor() as i32;
            assert!(!scorching([x, y, z], &sample), "{a:?} -> {b:?}");
        }
        if player.position.distance_squared(goal) < 0.00001 && player.grounded {
            return;
        }
    }
    panic!(
        "{realm:?}: could not traverse {a:?} -> {b:?}, stopped at {:?}",
        player.position
    );
}

#[test]
fn native_player_traverses_and_retraces_each_route_with_no_flight() {
    for seed in SEEDS {
        for realm in Realm::ALL {
            let realm_camp = camp(seed, realm);
            let sample = |p| realm_camp.sample(p);
            let route = cave_route(seed, realm);
            let points: Vec<_> = route_points(&route).collect();
            let mut player = Player::new(center(points[0]));
            for step in points.windows(2) {
                traverse(step[0], step[1], &mut player, sample, realm);
            }
            assert!(player.position.distance(center(route.chamber)) < 0.001);
            for step in points.windows(2).rev() {
                traverse(step[1], step[0], &mut player, sample, realm);
            }
            assert!(player.position.distance(center(points[0])) < 0.001);
            assert!(!player.flying);
        }
    }
}

#[test]
fn cave_seams_are_independent_of_chunk_origin_and_request_order() {
    for realm in Realm::ALL {
        let seed = 67_309;
        for origin @ [ox, oz] in [[-8, -16], [-8, -24], [-8, -40], [120, -152], [-248, 200]] {
            let reference = generate_at(seed, realm, origin, GENERATOR_VERSION);
            let [rx, rz] = region_at([ox as i32, 0, oz as i32]);
            let regions = [[rx, rz], [rx + 1, rz], [rx, rz + 1], [rx + 1, rz + 1]];
            let map = Terrain::new(seed, realm, regions);
            let reverse = Terrain::new(seed, realm, regions.into_iter().rev());
            for region in regions {
                assert_eq!(map.chunks[&region].blocks, reverse.chunks[&region].blocks);
            }
            for z in 0..SIDE {
                for x in 0..SIDE {
                    for y in MIN_Y..MAX_Y {
                        let p = [ox as i32 + x, y, oz as i32 + z];
                        assert_eq!(reference.get(x, y, z), map.sample(p), "{realm:?} {p:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn distant_cave_systems_repeat_across_chunks_within_world_height() {
    for realm in Realm::ALL {
        for seed in [42, 67_309] {
            // Separate search areas so a single cavern crossing a seam cannot
            // satisfy the test. The dry Lowlands candidates avoid the riverbeds.
            let mut occupied_areas = 0;
            for [west, north] in [[8, -15], [-21, -16], [11, 12], [-17, 12]] {
                let area = (north..north + 8).flat_map(|z| (west..west + 8).map(move |x| [x, z]));
                if area
                    .into_iter()
                    .any(|region| has_new_cavity(seed, realm, region))
                {
                    occupied_areas += 1;
                }
            }
            assert!(occupied_areas >= 2, "{realm:?} {seed}: {occupied_areas}");
        }
    }
}

fn has_new_cavity(seed: u64, realm: Realm, region: Region) -> bool {
    let old = generate_versioned(seed, realm, region, 1);
    let new = generate(seed, realm, region);
    let mut has_cavity = false;
    for x in 0..SIDE {
        for z in 0..SIDE {
            assert_eq!(old.get(x, MIN_Y, z), new.get(x, MIN_Y, z));
            assert_eq!(new.get(x, MAX_Y, z), Air);
            has_cavity |= (MIN_Y + 3..MAX_Y - 4).any(|y| {
                old.get(x, y, z).solid()
                    && new.get(x, y, z) == Air
                    && (y + 3..=y + 8).any(|above| new.get(x, above, z).opaque())
                    && cave_walkable([x, y, z], |[x, y, z]| new.get(x, y, z))
            });
        }
    }
    has_cavity
}

#[test]
fn default_chambers_expose_distinct_rock_and_realm_formations() {
    const SEED: u64 = 67_309;
    for realm in Realm::ALL {
        let terrain = camp(SEED, realm);
        let [cx, cy, cz] = cave_route(SEED, realm).chamber;
        let mut exposed = [0; Block::ALL.len()];
        for x in cx - 8..=cx + 8 {
            for z in cz - 10..=cz + 10 {
                for y in cy - 3..=cy + 9 {
                    let block = terrain.sample([x, y, z]);
                    if block == Air {
                        for [dx, dy, dz] in [
                            [0, 1, 0],
                            [0, -1, 0],
                            [1, 0, 0],
                            [-1, 0, 0],
                            [0, 0, 1],
                            [0, 0, -1],
                        ] {
                            let next = terrain.sample([x + dx, y + dy, z + dz]);
                            exposed[next as usize] += 1;
                        }
                    }
                }
            }
        }
        let palette = match realm {
            Realm::Lowlands => &[Stone, Clay, Slate, Lamp][..],
            Realm::Cinderdeep => &[Basalt, Slate, Ember],
            Realm::Skyreach => &[Chalk, Slate, Stone, Crystal],
        };
        for &material in palette {
            assert!(exposed[material as usize] > 0, "{realm:?} {material:?}");
        }
    }
}
