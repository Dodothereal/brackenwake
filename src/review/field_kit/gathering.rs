use super::*;
use crate::player::{Player, raycast};
use crate::review::aim_at_marker;
use crate::{DEPARTURE_SECONDS, REACH};

const SEARCH_RADIUS: i32 = 48;

pub(super) async fn record(film: &mut Film, live: &mut Live, atlas: &Atlas) -> Result<()> {
    let plot = film.plot;
    film.chapter = "reserve starter supplies";
    film.open(live, Panel::Cache(plot.cache()))?;
    let before = film.stock(&mut live.game);
    let (cache, kit) = live
        .game
        .cache_inventory(plot.cache())
        .ok_or("starter cache missing")?;
    for slot in 0..SLOTS {
        cache.store_from_kit(kit, slot);
    }
    require(
        kit.slots.iter().all(Option::is_none) && kit.cursor.is_none(),
        "could not reserve all remaining starter stock in the outpost cache",
    )?;
    film.receipt(
        live,
        before,
        "stow starter stock",
        Some(plot.cache()),
        "Remaining boards, stone, slate, lamps and sod samples moved to the cache",
        &[],
    )?;
    film.shot(
        live,
        atlas,
        "starter-reserve",
        "Reserve the starter supplies / empty the Field Kit for gathering",
        32,
    )
    .await?;

    // Five logs yield 20 boards for travel, kiln and fuel, the tool, finishes and rail.
    // The other two logs go into the Waypost and the first bricks.
    film.chapter = "Lowlands gathering";
    gather(
        film,
        live,
        atlas,
        &[(Log, 7), (Stone, 8), (Clay, 4), (Sand, 1)],
    )
    .await?;
    cut_to_outpost(film, live, atlas)?;
    film.shot(
        live,
        atlas,
        "back-at-outpost",
        "Camera cut / bring the Lowlands harvest back to the outpost",
        16,
    )
    .await?;

    film.chapter = "Waypost circuit";
    film.open(live, Panel::FieldKit)?;
    film.craft(live, Boards, 5, false)?;
    film.craft(live, Gate, 1, false)?;
    film.shot(
        live,
        atlas,
        "craft-waypost",
        "Saw five logs into boards and assemble the Waypost",
        30,
    )
    .await?;
    film.caption = "Place the crafted Waypost at the Lowlands outpost".into();
    film.place(live, atlas, plot.waypost(), Gate).await?;
    let cinder_camp = travel(film, live, atlas, Realm::Cinderdeep, false, Gate).await?;

    film.chapter = "Cinderdeep gathering";
    gather(film, live, atlas, &[(Basalt, 5), (Ember, 1)]).await?;
    return_to_camp(film, live, atlas, cinder_camp).await?;
    travel(film, live, atlas, Realm::Lowlands, true, Anchor).await?;
    let sky_camp = travel(film, live, atlas, Realm::Skyreach, true, Anchor).await?;

    film.chapter = "Skyreach gathering";
    gather(film, live, atlas, &[(Bloom, 4), (Chalk, 3)]).await?;
    return_to_camp(film, live, atlas, sky_camp).await?;
    travel(film, live, atlas, Realm::Lowlands, false, Anchor).await?;
    cut_to_outpost(film, live, atlas)?;
    film.shot(
        live,
        atlas,
        "return-outpost",
        "Camera cut / return to the outpost workshop",
        15,
    )
    .await?;
    film.open(live, Panel::FieldKit)?;
    film.shot(
        live,
        atlas,
        "gathered-supplies",
        "Field Kit / materials gathered in all three realms",
        27,
    )
    .await
}

async fn gather(
    film: &mut Film,
    live: &mut Live,
    atlas: &Atlas,
    materials: &[(Block, u16)],
) -> Result<()> {
    let origin = position(live);
    prepare_sites(&mut live.game.terrain, origin);
    for &(block, count) in materials {
        for index in 0..count {
            let current = position(live);
            let (stance, target) = find_site(&live.game, origin, block).ok_or_else(|| {
                let terrain = &live.game.terrain;
                format!(
                    "{} seed {}: no reachable {} for harvest {}/{count} near {origin:?}",
                    terrain.realm.name(),
                    terrain.seed,
                    block.name(),
                    index + 1
                )
            })?;
            let cut = stance != current;
            film.panel = None;
            let realm = live.game.terrain.realm.name();
            let subject = format!("{realm} / harvest {} {}/{count}", block.name(), index + 1);
            if cut || index == 0 {
                let previous = vec2(live.game.player.yaw, live.game.player.pitch);
                if cut {
                    cut_to(film, live, stance, block.name())?;
                }
                aim(live, center(target) + Vec3::Y * 0.40);
                let caption = if cut {
                    live.prime_view(atlas);
                    format!("Camera cut / {subject}")
                } else {
                    film.caption = subject.clone();
                    film.turn_from(live, atlas, previous).await?;
                    subject.clone()
                };
                let name = format!(
                    "harvest-{}",
                    block.name().to_ascii_lowercase().replace(' ', "-")
                );
                film.shot(live, atlas, &name, &caption, 15).await?;
            }
            film.caption = subject;
            film.harvest(live, atlas, target, block).await?;
        }
    }
    Ok(())
}

fn cut_to(film: &mut Film, live: &mut Live, stance: Pos, site: &str) -> Result<()> {
    let terrain = &mut live.game.terrain;
    terrain.prepare(world::region_at(stance));
    require(
        walkable(terrain, stance),
        format!(
            "{} camera cut has no dry footing at {stance:?}",
            terrain.realm.name()
        ),
    )?;
    film.panel = None;
    let player = &mut live.game.player;
    player.position = feet(stance);
    player.velocity = Vec3::ZERO;
    player.grounded = false;
    player.flying = false;
    live.mining.reset();
    live.chips.clear();
    film.row(live, "camera cut", Some(stance), site, &[], "")
}

fn cut_to_outpost(film: &mut Film, live: &mut Live, atlas: &Atlas) -> Result<()> {
    cut_to(film, live, film.plot.stance(), "outpost workshop")?;
    aim(live, center(film.plot.at(0, 0, 1)));
    live.prime_view(atlas);
    Ok(())
}

async fn return_to_camp(
    film: &mut Film,
    live: &mut Live,
    atlas: &Atlas,
    stance: Pos,
) -> Result<()> {
    let camp = film
        .camp_wayposts
        .iter()
        .find_map(|&(realm, marker)| (realm == live.game.terrain.realm).then_some(marker))
        .ok_or("missing reciprocal Camp Waypost")?;
    film.chapter = "Waypost circuit";
    cut_to(film, live, stance, "camp Waypost")?;
    aim(live, center(camp));
    live.prime_view(atlas);
    film.shot(
        live,
        atlas,
        "return-to-camp",
        "Camera cut / return to the reciprocal Camp Waypost",
        15,
    )
    .await
}

async fn travel(
    film: &mut Film,
    live: &mut Live,
    atlas: &Atlas,
    destination: Realm,
    reverse: bool,
    kind: Block,
) -> Result<Pos> {
    film.panel = None;
    let source = live.game.terrain.realm;
    let previous = vec2(live.game.player.yaw, live.game.player.pitch);
    let marker = if kind == Gate {
        let placed = film.plot.waypost();
        aim(live, center(placed));
        placed
    } else {
        aim_at_marker(live).ok_or("no reciprocal Camp Waypost in reach")?;
        live.hit().ok_or("reciprocal Waypost lost")?.block
    };
    require(
        live.game.terrain.sample(marker) == kind,
        format!("{} should use a {}", source.name(), kind.name()),
    )?;
    let action = if reverse { "Shift-R" } else { "R" };
    let detail = format!("{action} / {} to {}", source.name(), destination.name());
    film.caption = detail.clone();
    film.turn_from(live, atlas, previous).await?;
    let before = film.stock(&mut live.game);
    if source == Realm::Lowlands {
        film.outpost_while_away = film.outpost_stock(&mut live.game);
    }
    film.row(live, "activate Waypost", Some(marker), &detail, &[], "")?;
    require(
        live.hit().is_some_and(|hit| hit.block == marker)
            && live.begin_departure(film.now(), reverse),
        format!("Waypost departure failed: {detail}"),
    )?;
    let limit = (DEPARTURE_SECONDS * FPS as f32).ceil() as usize + 1;
    for _ in 0..limit {
        film.draw(live, atlas, Movement::default(), None).await?;
        if live.finish_departure(film.now()) {
            break;
        }
    }
    require(
        live.game.terrain.realm == destination,
        format!("Waypost arrival failed: {detail}"),
    )?;
    film.receipt(live, before, "arrive by Waypost", None, &detail, &[])?;
    let stance = position(live);
    live.prime_view(atlas);
    aim_at_marker(live).ok_or("arrival has no reachable return marker")?;
    let arrival = live.hit().ok_or("arrival Waypost lost")?.block;
    require(
        live.game.terrain.sample(arrival) == Anchor,
        format!("missing created Camp Waypost in {}", destination.name()),
    )?;
    if !film.camp_wayposts.contains(&(destination, arrival)) {
        film.camp_wayposts.push((destination, arrival));
    }
    film.row(
        live,
        "find reciprocal Waypost",
        Some(arrival),
        Anchor.name(),
        &[],
        "",
    )?;
    let name = format!("arrive-{}", destination.name().to_ascii_lowercase());
    film.shot(live, atlas, &name, &detail, 29).await?;
    Ok(stance)
}

fn position(live: &Live) -> Pos {
    live.game.player.position.floor().as_ivec3().to_array()
}

fn prepare_sites(terrain: &mut Terrain, [x, y, z]: Pos) {
    let margin = SEARCH_RADIUS + REACH.ceil() as i32;
    let low = world::region_at([x - margin, y, z - margin]);
    let high = world::region_at([x + margin, y, z + margin]);
    for rx in low[0]..=high[0] {
        for rz in low[1]..=high[1] {
            terrain.prepare([rx, rz]);
        }
    }
}

fn find_site(game: &Expedition, [x, _, z]: Pos, material: Block) -> Option<(Pos, Pos)> {
    let terrain = &game.terrain;
    let current = game.player.position.floor().as_ivec3().to_array();
    if safe_stance(terrain, current)
        && let Some(target) = visible_material(terrain, game.player.eye(), current, material)
    {
        return Some((current, target));
    }
    for radius in 0..=SEARCH_RADIUS {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx.abs().max(dz.abs()) != radius {
                    continue;
                }
                for y in (world::MIN_Y + 2..world::MAX_Y).rev() {
                    let stance = [x + dx, y, z + dz];
                    if safe_stance(terrain, stance)
                        && let Some(target) = visible_material(
                            terrain,
                            Player::new(feet(stance)).eye(),
                            stance,
                            material,
                        )
                    {
                        return Some((stance, target));
                    }
                }
            }
        }
    }
    None
}

fn safe_stance(terrain: &Terrain, [x, y, z]: Pos) -> bool {
    walkable(terrain, [x, y, z])
        && !matches!(terrain.sample([x, y - 1, z]), Log | Leaves)
        && (terrain.realm != Realm::Cinderdeep
            || [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)]
                .into_iter()
                .all(|(dx, dz)| terrain.sample([x + dx, y - 1, z + dz]) != Ember))
}

fn visible_material(terrain: &Terrain, eye: Vec3, [x, y, z]: Pos, material: Block) -> Option<Pos> {
    for distance in 1..=5_i32 {
        for dx in -distance..=distance {
            for dz in -distance..=distance {
                if dx.abs().max(dz.abs()) != distance {
                    continue;
                }
                for dy in [0, -1, 1, -2, 2, -3, 3, -4, 4] {
                    let target = [x + dx, y + dy, z + dz];
                    if target[1] <= world::MIN_Y || terrain.sample(target) != material {
                        continue;
                    }
                    let ray = center(target) + Vec3::Y * 0.40 - eye;
                    if ray.length_squared() <= REACH.powi(2)
                        && raycast(eye, ray, REACH, |pos| terrain.sample(pos))
                            .is_some_and(|hit| hit.block == target)
                    {
                        return Some(target);
                    }
                }
            }
        }
    }
    None
}
