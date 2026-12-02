use super::{
    Air, Basalt, Block, Chalk, Chunk, Clay, Crystal, Ember, Island, MAX_Y, MIN_Y, Point, Pos,
    Realm, SIDE, START_ISLAND, Slate, Stone, WATER_Y, Water, cinder_floor, ellipse, fill, grid,
    hash, island_bounds, jittered, lowlands, near_chunk, noise, spawn,
};

/// Foot positions on the camp cave's dry route in current base terrain.
/// Use the center of the X/Z voxel when placing a player at a landmark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaveRoute {
    pub name: &'static str,
    /// From the camp spawn to the outside entrance, inclusive.
    pub approach: Vec<Pos>,
    pub entrance: Pos,
    pub chamber: Pos,
    /// Cardinal steps from the entrance through the passage to the chamber, inclusive.
    /// Upward steps require the normal player jump.
    pub waypoints: Vec<Pos>,
}

/// Tests a centered foot position against loaded terrain, including player edits.
/// The two body voxels must be dry and clear, and the support must be safe to stand on.
pub fn cave_walkable([x, y, z]: Pos, mut sample: impl FnMut(Pos) -> Block) -> bool {
    if !(MIN_Y + 1..MAX_Y - 1).contains(&y) {
        return false;
    }
    let floor = sample([x, y - 1, z]);
    floor.solid()
        && floor != Ember
        && [y, y + 1].into_iter().all(|body| {
            let block = sample([x, body, z]);
            !block.solid() && !block.is_liquid()
        })
}

pub fn cave_route(seed: u64, realm: Realm) -> CaveRoute {
    let (name, mouth, end) = match realm {
        Realm::Lowlands => ("Clayfold Cavern", -11, [-5, -36]),
        Realm::Cinderdeep => ("Red Sill Fault", -11, [6, -36]),
        Realm::Skyreach => ("Chalkglass Grotto", -10, [3, -18]),
    };
    let rim_start = if realm == Realm::Skyreach { -3 } else { -5 };
    let mut approach = vec![spawn(seed, realm)];
    for z in (rim_start..0).rev() {
        let last = approach.last().unwrap()[1];
        let surface = surface(seed, realm, [0, i64::from(z)]);
        approach.push([0, (surface + 1).clamp(last - 1, last + 1), z]);
    }
    let last = approach.last().unwrap()[1];
    let mouth_rim = (1..=2)
        .map(|step| surface(seed, realm, [0, i64::from(mouth - step)]))
        .min()
        .unwrap();
    let mouth_y = (mouth_rim - 5).clamp(last + mouth - rim_start, last - 2);
    for z in (mouth..rim_start).rev() {
        approach.push([0, ramp(last, mouth_y, rim_start - z, rim_start - mouth), z]);
    }

    let [end_x, end_z] = end;
    let end_point = end.map(i64::from);
    let length = mouth - end_z;
    let bits = hash(seed ^ salt(realm), end_point);
    let desired = match realm {
        Realm::Lowlands => (surface(seed, realm, end_point) - 13).min(mouth_y - 13),
        Realm::Cinderdeep => -7 - (bits % 3) as i32,
        Realm::Skyreach => {
            let (bottom, top) = island_bounds(seed, START_ISLAND, end_point).unwrap();
            (top - 11).max(bottom + 3).min(mouth_y - 4)
        }
    };
    let end_y = desired.clamp((mouth_y - length).max(MIN_Y + 5), mouth_y - 1);
    let bend_at = match realm {
        Realm::Lowlands => 10 + (bits % 4) as i32,
        Realm::Cinderdeep => 9 + (bits % 5) as i32,
        Realm::Skyreach => 4,
    };
    let mut waypoints = vec![[0, mouth_y, mouth]];
    let mut x = 0;
    for step in 1..=length {
        let y = ramp(mouth_y, end_y, step, length);
        let z = mouth - step;
        waypoints.push([x, y, z]);
        if step >= bend_at && step < bend_at + end_x.abs() * 2 && (step - bend_at) % 2 == 0 {
            x += end_x.signum();
            waypoints.push([x, y, z]);
        }
    }
    if realm == Realm::Skyreach {
        fit_shelf_route(seed, &mut approach, &mut waypoints, rim_start);
    }
    CaveRoute {
        name,
        approach,
        entrance: waypoints[0],
        chamber: *waypoints.last().unwrap(),
        waypoints,
    }
}

fn fit_shelf_route(seed: u64, approach: &mut [Pos], waypoints: &mut [Pos], rim_start: i32) {
    let mut bounds: Vec<_> = waypoints[1..]
        .iter()
        .map(|&[x, _, z]| {
            let (bed, top) =
                island_bounds(seed, START_ISLAND, [i64::from(x), i64::from(z)]).unwrap();
            (bed + 2, top - 5)
        })
        .collect();
    // Work back from the chamber so lowering an early step cannot strand the
    // route below a thicker part of the shelf later on.
    for step in (0..bounds.len() - 1).rev() {
        let next = bounds[step + 1];
        bounds[step].0 = bounds[step].0.max(next.0 - 1);
        bounds[step].1 = bounds[step].1.min(next.1 + 1);
    }
    let [_, desired, mouth] = waypoints[0];
    let (rim, rim_y, low, high) = approach[..=(-rim_start) as usize]
        .iter()
        .rev()
        .find_map(|&[_, y, z]| {
            let distance = z - mouth;
            let low = (y - distance).max(bounds[0].0 - 1);
            let high = (y + distance).min(bounds[0].1 + 1);
            (low <= high).then_some((z, y, low, high))
        })
        .expect("the starting shelf has space to reach the cave mouth");
    let chamber_bed = bounds.last().unwrap().0;
    let mut y = desired.clamp(low.max((chamber_bed + 4).min(high)), high);
    waypoints[0][1] = y;
    for p in &mut approach[(-rim + 1) as usize..] {
        p[1] = ramp(rim_y, y, rim - p[2], rim - mouth);
    }
    for (p, (bed, cap)) in waypoints[1..].iter_mut().zip(bounds) {
        y = p[1].clamp(bed.max(y - 1), cap.min(y + 1));
        p[1] = y;
    }
}

fn ramp(start: i32, end: i32, step: i32, length: i32) -> i32 {
    start + ((end - start) * step + length / 2).div_euclid(length)
}

fn salt(realm: Realm) -> u64 {
    match realm {
        Realm::Lowlands => 0x92CE_7B83_5F3D_6E89,
        Realm::Cinderdeep => 0x474D_834A_1893_7B9D,
        Realm::Skyreach => 0xBA96_82F5_40FD_6AC7,
    }
}

fn surface(seed: u64, realm: Realm, point: Point) -> i32 {
    match realm {
        Realm::Lowlands => lowlands(seed, point).top,
        Realm::Cinderdeep => cinder_floor(seed, point),
        Realm::Skyreach => island_bounds(seed, START_ISLAND, point).unwrap().1,
    }
}

#[derive(Clone, Copy)]
struct Station {
    point: Point,
    feet: i32,
}

impl From<Pos> for Station {
    fn from([x, feet, z]: Pos) -> Self {
        Self {
            point: [i64::from(x), i64::from(z)],
            feet,
        }
    }
}

struct Excavation<'a> {
    chunk: &'a mut Chunk,
    origin: Point,
    seed: u64,
    realm: Realm,
    shelf: Option<Island>,
}

impl Excavation<'_> {
    fn column(&mut self, local: Point) -> &mut [Block] {
        self.chunk.column(local[0] as i32, local[1] as i32)
    }

    /// The natural shelf always retains a floor and a rock cap.
    fn shell(&self, point: Point) -> Option<(i32, i32)> {
        match self.shelf {
            Some(island) => {
                island_bounds(self.seed, island, point).map(|(bottom, top)| (bottom + 2, top - 2))
            }
            None => Some((MIN_Y + 3, MAX_Y - 3)),
        }
    }

    fn passage(&mut self, stations: &[Station], wide: bool, portal: Option<i64>) {
        const COLUMNS: usize = (SIDE * SIDE) as usize;
        let width: i64 = if wide { 3 } else { 2 };
        let liner = width + 1;
        let mut nearest = [None; COLUMNS];
        for &station in stations {
            let [cx, cz] = station.point;
            for [x, z] in clipped(self.origin, station.point, [liner; 2]) {
                let px = self.origin[0] + x;
                let pz = self.origin[1] + z;
                let distance = (px - cx).pow(2) + (pz - cz).pow(2);
                if distance > liner * liner {
                    continue;
                }
                let index = (x + z * i64::from(SIDE)) as usize;
                if nearest[index].is_none_or(|(best, _)| distance < best) {
                    nearest[index] = Some((distance, station));
                }
            }
        }
        let geology = Geology::new(self.seed, self.realm);
        for (index, station) in nearest.into_iter().enumerate() {
            let Some((distance, station)) = station else {
                continue;
            };
            let local = [
                index as i64 % i64::from(SIDE),
                index as i64 / i64::from(SIDE),
            ];
            let point = [self.origin[0] + local[0], self.origin[1] + local[1]];
            let Some((bed, cap)) = self.shell(point) else {
                continue;
            };
            let arch = portal.is_some_and(|mouth| (mouth - 2..=mouth).contains(&point[1]));
            let rock = geology.column(point);
            let edge = distance > 2;
            let floor = (station.feet + i32::from(edge)).max(bed);
            let vaulted = !edge && wide && self.realm == Realm::Cinderdeep && !arch;
            let ceiling = (station.feet
                + if vaulted {
                    4 + i32::from(rock.vein > 0.15)
                } else if edge {
                    2
                } else {
                    3
                })
            .min(cap);
            if ceiling - floor < 1 {
                continue;
            }
            // Keep the engineered Red Sill aisle free of competing Ember seams.
            // The outer liner, side passage, and chamber retain natural strata.
            let allow_ember =
                self.realm != Realm::Cinderdeep || portal.is_none() || distance > width * width;
            let column = self.column(local);
            rock.line(column, floor, ceiling + 2, allow_ember);
            if distance > width * width || (distance > 4 && rock.vein < -0.36 && !arch) {
                continue;
            }
            fill(column, floor - 2, floor - 1, rock.tread());
            fill(column, floor, ceiling, Air);
            if arch {
                fill(
                    column,
                    ceiling + 1,
                    ceiling + 1,
                    rock.lining(ceiling + 1, allow_ember),
                );
            }
        }
    }

    fn approach(&mut self, station: Station, width: i64, cross_axis: usize, open: bool) {
        let geology = Geology::new(self.seed, self.realm);
        let mut radii = [0; 2];
        radii[cross_axis] = width;
        for local @ [x, z] in clipped(self.origin, station.point, radii) {
            let p = [self.origin[0] + x, self.origin[1] + z];
            let across = (p[cross_axis] - station.point[cross_axis]).abs();
            let natural = surface(self.seed, self.realm, p);
            let feet = station.feet + i32::from(across >= 2);
            if !open && natural + 1 == feet {
                continue;
            }
            let rock = geology.column(p);
            let column = self.column(local);
            fill(column, feet - 2, feet - 1, rock.tread());
            let top = if open {
                (natural + 3).max(feet + 3)
            } else {
                feet + 3
            };
            fill(column, feet, top, Air);
        }
    }

    fn chamber(&mut self, center: Station, radii: [i64; 2], rise: i32, aisle: &[Station]) {
        let geology = Geology::new(self.seed, self.realm);
        for local @ [x, z] in clipped(self.origin, center.point, radii.map(|r| r + 2)) {
            let point = [self.origin[0] + x, self.origin[1] + z];
            let d = ellipse(point, center.point, radii.map(|r| r as f64));
            if d > 1.65 {
                continue;
            }
            let roughness = noise(geology.seed ^ 0x11, point, 5);
            let edge = 1.0 - d + roughness * 0.18;
            let Some((bed, shell)) = self.shell(point) else {
                continue;
            };
            let rock = geology.column(point);
            let height = 3 + (edge.max(0.0).sqrt() * f64::from(rise)) as i32;
            let off_aisle = aisle.iter().all(|station| {
                let [sx, sz] = station.point;
                (point[0] - sx).abs().max((point[1] - sz).abs()) > 3
            });
            let delta = if off_aisle && roughness < -0.22 {
                -1
            } else {
                0
            };
            let fissure = self.realm == Realm::Cinderdeep
                && off_aisle
                && (0.18..0.94).contains(&d)
                && ((point[0] - center.point[0]) as f64
                    - (point[1] - center.point[1]) as f64 * 0.45
                    + roughness * 3.0)
                    .abs()
                    < 1.35;
            let floor = (center.feet + delta - if fissure { 2 } else { 0 }).max(bed);
            let natural_cap = match self.realm {
                Realm::Lowlands => lowlands(self.seed, point).top - 3,
                Realm::Cinderdeep => cinder_floor(self.seed, point) - 2,
                Realm::Skyreach => shell,
            };
            let ceiling = (center.feet + height).min(natural_cap).min(shell);
            if ceiling - floor < 2 {
                continue;
            }
            let realm = self.realm;
            let column = self.column(local);
            rock.line(column, floor, ceiling + 2, true);
            if edge <= 0.0 {
                continue;
            }
            fill(column, floor, ceiling, Air);
            fill(
                column,
                floor - 1,
                floor - 1,
                if fissure { Ember } else { rock.tread() },
            );
            if off_aisle {
                rock.formations(column, realm, floor, ceiling, roughness, d);
            }
        }
    }

    fn marker(&mut self, station: Station, offset: i64, height: i32, material: Block) {
        let point = [station.point[0] + offset, station.point[1]];
        for local in clipped(self.origin, point, [0; 2]) {
            let y = station.feet + height;
            let tread = Geology::new(self.seed, self.realm).column(point).tread();
            let column = self.column(local);
            if !column[(y - MIN_Y - 1) as usize].solid()
                && !column[(y - MIN_Y + 1) as usize].solid()
            {
                fill(column, y - 1, y - 1, tread);
            }
            fill(column, y, y, material);
        }
    }

    fn red_sill_trail(&mut self, stem: &[Station], fork: Station, chamber: Station) {
        let first_turn = stem
            .windows(2)
            .find(|pair| pair[0].point[1] == pair[1].point[1])
            .unwrap()[1]
            .point[1];
        let entry = stem[2].point[1];
        let bend_lantern = first_turn - 3;
        let last_lantern = chamber.point[1] + 5;
        let middle = (bend_lantern - 4).max(last_lantern + 3);
        let lantern_rows = [entry, entry - 4, bend_lantern, last_lantern];

        for (i, station) in stem.iter().enumerate() {
            let [x, z] = station.point;
            let feet = station.feet;
            let lantern = lantern_rows.contains(&z)
                || (z == middle && bend_lantern - middle >= 3 && z != fork.point[1]);
            let previous = i.checked_sub(1).map(|p| stem[p]);
            let next = stem.get(i + 1);
            let turn =
                previous.is_some_and(|s| s.point[1] == z) || next.is_some_and(|s| s.point[1] == z);
            let step = previous.is_some_and(|s| s.feet > feet)
                && (z.rem_euclid(3) == 1 || z == chamber.point[1] + 2);
            if z >= chamber.point[1] + 2 && (turn || step || z == first_turn - 1 || lantern) {
                for local in clipped(self.origin, [x, z], [0; 2]) {
                    fill(self.column(local), feet - 1, feet - 1, Block::Glaze);
                }
            }

            // Set the lantern to the east of the landing, beyond both treads
            // on a turning row. Hang the first bend's lantern farther down
            // the stair so it stays ahead of the player through the turn.
            if lantern && next.is_none_or(|s| s.point[1] != z) {
                for local in clipped(self.origin, [x + 1, z], [0; 2]) {
                    let column = self.column(local);
                    let (mount, lamp) = if z == bend_lantern {
                        let roof =
                            feet + 5 + i32::from(!column[(feet + 5 - MIN_Y) as usize].solid());
                        (roof, roof - 1)
                    } else {
                        (feet, feet + 1)
                    };
                    fill(column, mount, mount, Block::Glaze);
                    fill(column, lamp, lamp, Block::Lamp);
                }
            }
        }
    }
}

fn clipped([ox, oz]: Point, [cx, cz]: Point, [rx, rz]: Point) -> impl Iterator<Item = Point> {
    let edge = i64::from(SIDE - 1);
    let x = (cx - rx - ox).max(0)..=(cx + rx - ox).min(edge);
    let z = (cz - rz - oz).max(0)..=(cz + rz - oz).min(edge);
    z.flat_map(move |z| x.clone().map(move |x| [x, z]))
}

#[derive(Clone, Copy)]
struct Geology {
    seed: u64,
    realm: Realm,
}

impl Geology {
    fn new(seed: u64, realm: Realm) -> Self {
        Self {
            seed: seed ^ salt(realm),
            realm,
        }
    }

    fn column(self, point: Point) -> Strata {
        Strata {
            realm: self.realm,
            shift: (noise(self.seed ^ 0x37, point, 14) * 4.0).round() as i32,
            vein: noise(self.seed ^ 0x58, point, 9),
            bits: hash(self.seed ^ 0x69, point),
        }
    }
}

struct Strata {
    realm: Realm,
    shift: i32,
    vein: f64,
    bits: u64,
}

impl Strata {
    fn at(&self, y: i32) -> Block {
        let seam = y + self.shift;
        match self.realm {
            Realm::Lowlands => match seam.rem_euclid(15) {
                0..=1 => Clay,
                2 if self.vein < 0.35 => Chalk,
                8..=10 => Slate,
                _ => Stone,
            },
            Realm::Cinderdeep => match seam.rem_euclid(13) {
                0 if self.vein > 0.1 => Ember,
                0..=2 => Slate,
                _ => Basalt,
            },
            Realm::Skyreach => match seam.rem_euclid(11) {
                0..=2 => Slate,
                3 if self.vein > 0.2 && self.bits.is_multiple_of(3) => Crystal,
                3..=4 => Stone,
                _ => Chalk,
            },
        }
    }

    fn tread(&self) -> Block {
        match self.realm {
            Realm::Lowlands if self.vein < -0.28 => Clay,
            Realm::Lowlands => Stone,
            Realm::Cinderdeep if self.vein > -0.2 => Slate,
            Realm::Cinderdeep => Basalt,
            Realm::Skyreach => Chalk,
        }
    }

    fn lining(&self, y: i32, allow_ember: bool) -> Block {
        let rock = self.at(y);
        if rock == Ember && !allow_ember {
            Basalt
        } else {
            rock
        }
    }

    fn line(&self, column: &mut [Block], floor: i32, high: i32, allow_ember: bool) {
        for y in (floor - 2).max(MIN_Y + 1)..=high.min(MAX_Y - 1) {
            let block = &mut column[(y - MIN_Y) as usize];
            if matches!(*block, Stone | Chalk | Slate | Clay | Basalt | Ember) {
                *block = self.lining(y, allow_ember && y >= floor + 2);
            }
        }
    }

    fn formations(
        &self,
        column: &mut [Block],
        realm: Realm,
        floor: i32,
        ceiling: i32,
        roughness: f64,
        distance: f64,
    ) {
        match realm {
            Realm::Lowlands if roughness < -0.42 && distance > 0.4 => {
                fill(column, floor - 1, floor - 1, Clay);
                fill(column, floor, floor, Water);
            }
            Realm::Lowlands if distance > 0.3 && self.vein > 0.0 && self.bits.is_multiple_of(6) => {
                let length = 1 + ((self.bits >> 18) % 3) as i32;
                fill(
                    column,
                    (ceiling - length + 1).max(floor + 2),
                    ceiling,
                    Chalk,
                );
            }
            Realm::Cinderdeep
                if distance > 0.38 && self.vein > -0.1 && self.bits.is_multiple_of(8) =>
            {
                let length = 1 + ((self.bits >> 18) % 4) as i32;
                fill(
                    column,
                    (ceiling - length + 1).max(floor + 2),
                    ceiling,
                    Basalt,
                );
            }
            Realm::Skyreach
                if distance > 0.21 && self.vein > -0.38 && self.bits.is_multiple_of(5) =>
            {
                let height = 1 + ((self.bits >> 18) % 3) as i32;
                fill(
                    column,
                    floor,
                    (floor + height - 1).min(ceiling - 1),
                    Crystal,
                );
            }
            _ => {}
        }
    }
}

pub(super) fn stamp(seed: u64, realm: Realm, origin: Point, chunk: &mut Chunk) {
    let mut cave = Excavation {
        chunk,
        origin,
        seed,
        realm,
        shelf: (realm == Realm::Skyreach).then_some(START_ISLAND),
    };
    if near_chunk(origin, [0, -23], 26) {
        stamp_camp(&mut cave);
    }
    if realm != Realm::Skyreach {
        stamp_wild(&mut cave);
    }
}

fn stamp_camp(cave: &mut Excavation<'_>) {
    let route = cave_route(cave.seed, cave.realm);
    let entrance = Station::from(route.entrance);
    let chamber = Station::from(route.chamber);
    let stem: Vec<_> = route
        .waypoints
        .iter()
        .copied()
        .skip(1)
        .map(Station::from)
        .collect();
    let (rad, rise, junction, branch_length) = match cave.realm {
        Realm::Lowlands => ([8, 7], 5, -24, 8),
        Realm::Cinderdeep => ([8, 10], 8, -26, 10),
        Realm::Skyreach => ([7, 5], 3, -15, 6),
    };
    let branch_seed = hash(cave.seed ^ salt(cave.realm), [3, i64::from(junction)]);
    let direction = if branch_seed & 1 == 0 { 1 } else { -1 };
    let fork = *stem
        .iter()
        .find(|station| station.point[1] == i64::from(junction))
        .unwrap();
    let branch: Vec<_> = (0..=branch_length)
        .map(|step| Station {
            point: [fork.point[0] + step * direction, fork.point[1]],
            feet: fork.feet - (step / 4) as i32,
        })
        .collect();
    let pocket = *branch.last().unwrap();
    cave.chamber(
        pocket,
        [4 + (branch_seed % 2) as i64, 4],
        (rise - 2).max(1),
        &stem,
    );
    cave.passage(&branch, false, None);
    cave.chamber(chamber, rad, rise, &stem);
    cave.passage(&stem, true, Some(entrance.point[1]));
    for feet in route.approach.into_iter().skip(1) {
        let open = feet[2]
            <= if cave.realm == Realm::Skyreach {
                -4
            } else {
                -6
            };
        cave.approach(Station::from(feet), if open { 2 } else { 0 }, 0, open);
    }
    match cave.realm {
        Realm::Lowlands => {
            // Lamp blocks mark the entrance and illuminate the wet clay walls.
            cave.marker(stem[0], -2, 1, Block::Lamp);
            cave.marker(stem[7], 2, 1, Block::Lamp);
            cave.marker(stem[14], 2, 1, Block::Lamp);
            cave.marker(chamber, -3, 0, Block::Lamp);
        }
        Realm::Cinderdeep => cave.red_sill_trail(&stem, fork, chamber),
        Realm::Skyreach => cave.marker(stem[0], -2, 1, Crystal),
    }
}

fn outside_vista([x, z]: Point) -> bool {
    x.abs() > 108 || !(-82..=133).contains(&z)
}

fn stamp_wild(cave: &mut Excavation<'_>) {
    const SPACING: i64 = 64;
    const REACH: i64 = 29;
    for cell in grid(cave.origin, SPACING, REACH) {
        let bits = hash(cave.seed ^ salt(cave.realm) ^ 0x82, cell);
        let center = jittered(cell, SPACING, bits);
        if bits % 5 >= 3 || !outside_vista(center) || !near_chunk(cave.origin, center, REACH) {
            continue;
        }
        stamp_wild_system(cave, center, bits);
    }
}

fn stamp_wild_system(cave: &mut Excavation<'_>, point: Point, bits: u64) {
    let dir = [[1, 0], [0, 1], [-1, 0], [0, -1]][((bits >> 3) % 4) as usize];
    let mouth = [point[0] - dir[0] * 16, point[1] - dir[1] * 16];
    let start_y = surface(cave.seed, cave.realm, mouth) + 1;
    let center_y = surface(cave.seed, cave.realm, point);
    if cave.realm == Realm::Lowlands && (start_y <= WATER_Y + 2 || center_y < WATER_Y - 2) {
        return;
    }
    let end_y = (center_y - 10 - ((bits >> 36) % 4) as i32)
        .clamp((start_y - 16).max(MIN_Y + 5), (start_y + 7).min(MAX_Y - 12));
    let stations: Vec<_> = (0..=16)
        .map(|step| Station {
            point: [mouth[0] + dir[0] * step, mouth[1] + dir[1] * step],
            feet: ramp(start_y, end_y, step as i32, 16),
        })
        .collect();

    let center = stations[16];
    let sign = if bits & 64 == 0 { 1 } else { -1 };
    let fork = stations[11];
    let branch: Vec<_> = (0..=9)
        .map(|step| Station {
            point: [
                fork.point[0] + dir[1] * sign * step,
                fork.point[1] - dir[0] * sign * step,
            ],
            feet: fork.feet - (step / 3) as i32,
        })
        .collect();
    let pocket = branch[9];
    let long = 7 + ((bits >> 42) % 5) as i64;
    let short = 4 + ((bits >> 46) % 3) as i64;
    let radii = if dir[0] == 0 {
        [short, long]
    } else {
        [long, short]
    };
    let rise = if cave.realm == Realm::Lowlands { 4 } else { 7 };
    cave.chamber(pocket, [5, 5], rise - 1, &stations);
    cave.passage(&branch, false, None);
    cave.chamber(center, radii, rise, &stations);
    cave.passage(&stations, false, None);
    for &station in &stations[..4] {
        cave.approach(station, 1, usize::from(dir[0] != 0), true);
    }
}

pub(super) fn stamp_shelves(seed: u64, origin: Point, chunk: &mut Chunk, islands: &[Island]) {
    for &island in islands {
        if !outside_vista(island.center) || island.depth < 16.0 {
            continue;
        }
        let bits = hash(seed ^ salt(Realm::Skyreach), island.center);
        let length = 5 + ((bits >> 13) % 5) as i64;
        if bits & 0x40 != 0 || !near_chunk(origin, island.center, length + 6) {
            continue;
        }
        let [cx, cz] = island.center;
        let dir = if bits & 1 == 0 { [1, 0] } else { [0, 1] };
        let (bed, roof) = island_bounds(seed, island, island.center).unwrap();
        let feet = (roof - 10).max(bed + 3);
        let stations: Vec<_> = (-length..=length)
            .map(|step| Station {
                point: [cx + step * dir[0], cz + step * dir[1]],
                feet: feet + (step.abs() / 4) as i32,
            })
            .collect();
        let mut cave = Excavation {
            chunk,
            origin,
            seed,
            realm: Realm::Skyreach,
            shelf: Some(island),
        };
        let center = stations[length as usize];
        cave.chamber(center, [5 + (bits % 3) as i64, 6], 4, &stations);
        cave.chamber(stations[0], [4, 4], 2, &stations);
        cave.chamber(stations[stations.len() - 1], [4, 4], 3, &stations);
        cave.passage(&stations, false, None);
    }
}
