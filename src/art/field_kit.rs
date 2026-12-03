use super::{PERIOD, Tile, grain, mix, noise, phase, pigment, ramp};

pub(super) fn reed_mat() -> Tile {
    let straw = [
        [83, 63, 34],
        [136, 108, 48],
        [184, 155, 75],
        [222, 194, 110],
    ];
    let rush = [[49, 56, 32], [83, 94, 45], [128, 132, 62], [184, 176, 97]];
    Tile::new(|x, y| {
        let (column, row) = (x as i32 / 8, y as i32 / 8);
        // Each strand passes over two and under two, offset by one at each row.
        let twill = (column - row).rem_euclid(4);
        let (along, across, strand, overlap, palette) = if twill < 2 {
            (x, y, row, twill, &straw)
        } else {
            (y, x, column, 3 - twill, &rush)
        };
        let rib = across.rem_euclid(8.0) as i32;
        let end = along.rem_euclid(8.0) as i32;
        let curl = [-0.31, 0.19, 0.11, -0.02, 0.07, 0.02, -0.11, -0.23][rib as usize];
        let tuck = match (overlap, end) {
            (0, 0) | (1, 7) => 0.21,
            (0, 1) | (1, 6) => 0.09,
            _ => 0.0,
        };
        let fibers = noise(along, across, 6, 31, 239) * 0.22;
        let tone = grain(rib, strand, 241) * 0.16;
        ramp(palette, 0.46 + fibers + tone + curl - tuck)
    })
}

pub(super) fn rift_paver() -> Tile {
    let stone = [[25, 30, 48], [43, 53, 78], [66, 75, 110], [105, 117, 153]];
    let joint = [[26, 29, 43], [48, 47, 68], [76, 70, 97]];
    let mut tile = Tile::new(|x, y| {
        let u = x.min(31.0 - x);
        let v = y.min(31.0 - y);
        let edge = u.min(v).min((u + v - 4.0) * 0.7);
        let flecks = pigment(x, y, 251);
        if edge <= 0.0 {
            return ramp(&joint, 0.22 + flecks * 0.44);
        }
        let bevel = if edge <= 1.0 {
            if x + y < 31.0 { 0.26 } else { -0.21 }
        } else {
            0.0
        };
        let bedding = phase((x - y) * 2.0 + 1.9 * phase(y).sin()).cos() * 0.07;
        ramp(&stone, 0.32 + flecks * 0.43 + bedding + bevel)
    });
    // The cleft stays within the dressed block. Its lower lip catches mineral dust.
    let cleft = [
        (2., 23.),
        (9., 21.),
        (14., 15.),
        (21., 16.),
        (25., 9.),
        (29., 7.),
    ];
    let lip = cleft.map(|(x, y)| (x + 0.4, y + 1.4));
    tile.stroke(&lip, 1.35, [153, 158, 194], 0.88);
    tile.stroke(&cleft, 1.14, [22, 23, 40], 0.98);
    tile.stroke(
        &[(14., 15.), (12., 11.), (14., 7.)],
        0.63,
        [35, 38, 63],
        0.92,
    );
    tile.stroke(
        &[(15., 17.), (20., 18.), (24., 21.)],
        0.57,
        [112, 121, 164],
        0.66,
    );
    tile
}

pub(super) fn chalk_mosaic() -> Tile {
    let tesserae = [
        [[143, 126, 128], [206, 190, 169], [241, 228, 199]],
        [[81, 109, 110], [133, 171, 158], [186, 212, 184]],
        [[36, 67, 82], [63, 111, 121], [118, 166, 157]],
        [[152, 108, 76], [212, 168, 102], [245, 212, 141]],
    ];
    // Mirror one quadrant to make a four-point motif from individual chips.
    let quadrant = [[2, 0, 0, 0], [0, 0, 1, 0], [0, 1, 2, 2], [0, 0, 2, 3]];
    Tile::new(|x, y| {
        let (column, row) = (x as usize / 4, y as usize / 4);
        let (u, v) = (x as i32 % 4, y as i32 % 4);
        let flecks = pigment(x, y, 257);
        if u == 0 || v == 0 {
            return ramp(&[[115, 107, 108], [173, 159, 144]], 0.22 + flecks * 0.57);
        }
        let chip = quadrant[row.min(7 - row)][column.min(7 - column)];
        let shade = grain(column as i32, row as i32, 263) * 0.19;
        let bevel = if u == 1 || v == 1 { 0.12 } else { -0.15 };
        ramp(&tesserae[chip], 0.47 + flecks * 0.24 + shade + bevel)
    })
}

pub(super) fn marbled_brick() -> Tile {
    let clay = [[63, 39, 57], [113, 63, 79], [158, 95, 109], [199, 135, 142]];
    let vein = [[137, 88, 110], [188, 143, 155], [239, 209, 195]];
    Tile::new(|x, y| {
        let course = y as i32 / 16;
        let shifted = x as i32 + course * 8;
        let (u, v) = (shifted % 16, y as i32 % 16);
        let flecks = pigment(x, y, 269);
        if u == 0 || v == 0 {
            return ramp(&[[57, 48, 59], [105, 85, 88]], flecks);
        }
        let brick = (shifted / 16) % 2;
        let curl = phase(2.0 * u as f32 + 11.0 * brick as f32 + 7.0 * course as f32).sin();
        let warp = 3.7 * curl + 3.6 * (noise(x, y, 6, 5, 271) - 0.5);
        let seam = v as f32 - 7.0 + (u as f32 - 7.5) * 0.42 + warp;
        let glaze = 0.61 * (1.0 - seam.abs() / 4.8).clamp(0.0, 1.0);
        let thread = 0.36 * (1.0 - (seam + 2.8).abs() / 1.3).clamp(0.0, 1.0);
        let bevel = if u == 1 || v == 1 {
            0.14
        } else if u == 15 || v == 15 {
            -0.20
        } else {
            0.0
        };
        let body = ramp(&clay, 0.38 + flecks * 0.37 + bevel);
        mix(body, ramp(&vein, 0.49 + flecks * 0.44), glaze + thread)
    })
}

pub(super) fn copper_facet() -> Tile {
    let copper = [
        [76, 41, 46],
        [131, 62, 46],
        [181, 95, 54],
        [218, 138, 76],
        [246, 187, 111],
    ];
    let oxidized = [[41, 55, 53], [66, 90, 77], [111, 126, 96]];
    Tile::new(|x, y| {
        let center = (PERIOD - 1.0) * 0.5;
        let (dx, dy) = (x - center, y - center);
        let edge = center - dx.abs().max(dy.abs());
        let facet = dx.abs() + dy.abs() * 1.13;
        let hammer = pigment(x, y, 277);
        if edge < 1.0 {
            return ramp(&copper, 0.07 + hammer * 0.19);
        }
        if facet > 15.6 {
            let backing = ramp(&copper, 0.29 + hammer * 0.35 - (dx + dy) * 0.004);
            let patina = (noise(x, y, 8, 8, 281) - 0.40).max(0.0) * 1.5;
            return mix(backing, ramp(&oxidized, hammer), patina);
        }
        let plane = match (dx < 0.0, dy < 0.0) {
            (true, true) => 0.75,
            (false, true) => 0.57,
            (true, false) => 0.40,
            (false, false) => 0.23,
        };
        let chamfer = if facet > 13.7 {
            if dx + dy < 0.0 { 0.17 } else { -0.16 }
        } else {
            0.0
        };
        ramp(&copper, plane + hammer * 0.23 + chamfer - facet * 0.008)
    })
}
