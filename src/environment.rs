use std::f32::consts::TAU;

use crate::SIM_HZ;
use crate::world::Realm;

const DAY: u64 = 12 * 60 * SIM_HZ;
const TIDE: u64 = 6 * 60 * SIM_HZ;
const DEPARTURE: u64 = DAY * 23 / 100;
const SKYREACH_OFFSET: u64 = DAY * 7 / 100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub azimuth: f32,
    pub altitude: f32,
    pub daylight: f32,
    pub twilight: f32,
}

pub fn light(realm: Realm, tick: u64) -> Light {
    if realm == Realm::Cinderdeep {
        let phase = (tick % TIDE) as f32 / TIDE as f32;
        return Light {
            azimuth: -0.32,
            altitude: 0.27,
            daylight: 0.90 + 0.10 * (phase * TAU).cos(),
            twilight: 0.0,
        };
    }

    let offset = match realm {
        Realm::Lowlands => DEPARTURE,
        Realm::Skyreach => DEPARTURE + SKYREACH_OFFSET,
        Realm::Cinderdeep => unreachable!(),
    };
    let phase = ((tick % DAY + offset) % DAY) as f32 / DAY as f32;
    let arc = (phase - 0.25) * TAU;
    let altitude = 0.72 * arc.cos();
    Light {
        azimuth: -0.32 + arc,
        altitude,
        daylight: smooth(-0.15, 0.23, altitude),
        twilight: smooth(-0.24, -0.05, altitude) * (1.0 - smooth(-0.05, 0.30, altitude)),
    }
}

fn smooth(start: f32, end: f32, value: f32) -> f32 {
    let fraction = ((value - start) / (end - start)).clamp(0.0, 1.0);
    fraction * fraction * (3.0 - 2.0 * fraction)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_cycles_through_dusk_and_night_and_closes_at_the_same_tick() {
        let start = light(Realm::Lowlands, 0);
        let dusk = light(Realm::Lowlands, DAY / 2 - DEPARTURE);
        let night = light(Realm::Lowlands, DAY * 3 / 4 - DEPARTURE);
        assert!(start.altitude > 0.6 && start.daylight == 1.0);
        assert!(dusk.altitude.abs() < 0.001 && dusk.twilight > 0.9);
        assert!(night.altitude < -0.6 && night.daylight == 0.0);
        assert_eq!(light(Realm::Lowlands, DAY), start);
    }

    #[test]
    fn skyreach_leads_the_sunlit_cycle_and_cinderdeep_has_its_own_tide() {
        assert_eq!(
            light(Realm::Skyreach, 0),
            light(Realm::Lowlands, SKYREACH_OFFSET)
        );
        assert_eq!(light(Realm::Cinderdeep, 0).daylight, 1.0);
        assert!(light(Realm::Cinderdeep, TIDE / 2).daylight > 0.79);
        assert_eq!(light(Realm::Cinderdeep, TIDE), light(Realm::Cinderdeep, 0));
        for realm in Realm::ALL {
            assert!(light(realm, u64::MAX).altitude.is_finite());
        }
    }
}
