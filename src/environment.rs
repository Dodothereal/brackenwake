use std::f32::consts::TAU;

use macroquad::prelude::{Vec2, vec2};

use crate::SIM_HZ;
use crate::world::Realm;

const DAY: u64 = 12 * 60 * SIM_HZ;
const TIDE: u64 = 6 * 60 * SIM_HZ;
const DEPARTURE: u64 = DAY * 23 / 100;
const SKYREACH_OFFSET: u64 = DAY * 7 / 100;
const FRONT: u64 = 108 * SIM_HZ;
const CLEAR_START: u64 = 54 * SIM_HZ;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub azimuth: f32,
    pub altitude: f32,
    pub daylight: f32,
    pub twilight: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherKind {
    Rain,
    Ash,
    Spindrift,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub kind: WeatherKind,
    pub density: f32,
    pub wind: Vec2,
    pub seconds: f32,
}

pub fn weather(realm: Realm, seed: u64, tick: u64) -> Weather {
    let (kind, salt, likelihood, wind_speed) = match realm {
        Realm::Lowlands => (WeatherKind::Rain, 0x7fa8_9769_1e3a_6c42, 0.63, 2.4),
        Realm::Cinderdeep => (WeatherKind::Ash, 0x9014_15c5_aeb7_3d21, 0.78, 3.1),
        Realm::Skyreach => (WeatherKind::Spindrift, 0x55f4_03c9_c422_d8ea, 0.71, 4.7),
    };
    let seconds = (tick as f64 / SIM_HZ as f64) as f32;
    let Some(front_time) = tick.checked_sub(CLEAR_START) else {
        return Weather {
            kind,
            density: 0.0,
            wind: Vec2::ZERO,
            seconds,
        };
    };
    let sequence = front_time / FRONT;
    let phase = (front_time % FRONT) as f32 / FRONT as f32;
    let front = mix_bits(seed ^ salt ^ mix_bits(sequence));
    let arrives = unit(front) < likelihood;
    let envelope = smooth(0.06, 0.26, phase) * (1.0 - smooth(0.73, 0.96, phase));
    let density = if arrives {
        envelope * (0.53 + 0.47 * unit(front.rotate_left(27)))
    } else {
        0.0
    };
    let angle = unit(front.rotate_right(19)) * TAU;
    let breeze = 0.71 + 0.57 * unit(front.rotate_left(11));
    let wind = vec2(angle.cos(), angle.sin()) * (wind_speed * breeze * envelope);
    Weather {
        kind,
        density,
        wind,
        seconds,
    }
}

fn mix_bits(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn unit(value: u64) -> f32 {
    ((value >> 40) as f32) / 16_777_216.0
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
    fn seeded_fronts_build_and_clear_without_discontinuous_visible_wind() {
        for (realm, kind) in Realm::ALL.into_iter().zip([
            WeatherKind::Rain,
            WeatherKind::Ash,
            WeatherKind::Spindrift,
        ]) {
            for seed in [41, 535, u64::MAX] {
                let dry = weather(realm, seed, 0);
                assert_eq!(dry.kind, kind);
                assert_eq!(dry.density, 0.0);
                assert_eq!(dry.wind, Vec2::ZERO);
                let mut storms = 0;
                for front in 0..12 {
                    let start = CLEAR_START + front * FRONT;
                    let early = weather(realm, seed, start);
                    let middle = weather(realm, seed, start + FRONT / 2);
                    let late = weather(realm, seed, start + FRONT - 1);
                    assert_eq!(early.density, 0.0);
                    assert_eq!(early.wind, Vec2::ZERO);
                    assert_eq!(late.density, 0.0);
                    assert_eq!(late.wind, Vec2::ZERO);
                    assert!((0.0..=1.0).contains(&middle.density));
                    assert_eq!(middle, weather(realm, seed, start + FRONT / 2));
                    storms += usize::from(middle.density > 0.5);
                }
                assert!(storms > 0);
                assert!(weather(realm, seed, u64::MAX).seconds.is_finite());
            }
        }
        let tick = CLEAR_START + FRONT * 3 / 2;
        assert_ne!(
            weather(Realm::Lowlands, 41, tick),
            weather(Realm::Lowlands, 535, tick)
        );
    }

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
