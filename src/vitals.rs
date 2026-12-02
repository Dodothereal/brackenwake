use serde::{Deserialize, Serialize};

const MAX_HEALTH: f64 = 100.0;
const AIR_SECONDS: f64 = 12.0;
const AIR_REFILL_RATE: f64 = 4.0;
const DROWNING_RATE: f64 = 20.0;
const SCORCH_GRACE: f64 = 0.75;
const SCORCH_COOLING_RATE: f64 = 2.0;
const SCORCH_DAMAGE_RATE: f64 = 25.0;
const RECOVERY_DELAY: f64 = 4.0;
const RECOVERY_RATE: f64 = 10.0;
// With player gravity at 24 voxels/s², 14 voxels/s is a drop of about four voxels.
const SAFE_LANDING_SPEED: f64 = 14.0;
const IMPACT_DAMAGE_PER_SPEED: f64 = 5.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Vitals {
    health: f64,
    air_seconds: f64,
    scorch_seconds: f64,
    recovery_delay: f64,
    #[serde(skip)]
    grounded: bool,
    #[serde(skip)]
    descent_speed: f64,
    #[serde(skip)]
    drowning: bool,
    #[serde(skip)]
    burning: bool,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Exposure {
    pub grounded: bool,
    /// Signed Y velocity in voxels per second. Supply the pre-collision value on landing.
    pub airborne_vertical_speed: f32,
    /// True when the player's breathing point is submerged.
    pub underwater: bool,
    pub scorching: bool,
    pub sheltered: bool,
    pub flying: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VitalEvent {
    Impact,
    Cinders,
    Drowning,
    /// Emitted on reaching zero health. Replace vitals at safe arrival to resume play.
    Exhausted,
}

impl Default for Vitals {
    fn default() -> Self {
        Self {
            health: MAX_HEALTH,
            air_seconds: AIR_SECONDS,
            scorch_seconds: 0.0,
            recovery_delay: 0.0,
            grounded: false,
            descent_speed: 0.0,
            drowning: false,
            burning: false,
        }
    }
}

impl Vitals {
    /// Check persisted values before accepting a save snapshot.
    pub fn valid(&self) -> bool {
        (0.0..=MAX_HEALTH).contains(&self.health)
            && (0.0..=AIR_SECONDS).contains(&self.air_seconds)
            && (0.0..=SCORCH_GRACE).contains(&self.scorch_seconds)
            && (0.0..=RECOVERY_DELAY).contains(&self.recovery_delay)
    }

    pub fn health(&self) -> f32 {
        (self.health / MAX_HEALTH) as f32
    }

    pub fn breath(&self) -> f32 {
        (self.air_seconds / AIR_SECONDS) as f32
    }

    /// Advance by `dt` seconds at the sampled exposure. Flight pauses the hazard
    /// and recovery timers. Continuous hazards emit feedback when damage begins.
    /// `Exhausted` takes priority over all feedback.
    pub fn tick(&mut self, dt: f32, exposure: Exposure) -> Option<VitalEvent> {
        if !dt.is_finite() || dt <= 0.0 || self.health == 0.0 {
            return None;
        }
        if exposure.flying {
            self.grounded = false;
            self.descent_speed = 0.0;
            return None;
        }
        let dt = f64::from(dt);
        let impact = self.impact_damage(exposure);

        let drowning_time = if exposure.underwater {
            let remaining = self.air_seconds - dt;
            self.air_seconds = remaining.max(0.0);
            (-remaining).max(0.0)
        } else {
            self.air_seconds = (self.air_seconds + dt * AIR_REFILL_RATE).min(AIR_SECONDS);
            0.0
        };
        let burning_time = if exposure.scorching {
            let grace_left = SCORCH_GRACE - self.scorch_seconds;
            self.scorch_seconds = (self.scorch_seconds + dt).min(SCORCH_GRACE);
            (dt - grace_left).max(0.0)
        } else {
            self.scorch_seconds = (self.scorch_seconds - dt * SCORCH_COOLING_RATE).max(0.0);
            0.0
        };

        let event = if impact > 0.0 {
            Some(VitalEvent::Impact)
        } else if drowning_time > 0.0 && !self.drowning {
            Some(VitalEvent::Drowning)
        } else if burning_time > 0.0 && !self.burning {
            Some(VitalEvent::Cinders)
        } else {
            None
        };
        self.drowning = drowning_time > 0.0;
        self.burning = burning_time > 0.0;

        // A landing is an instant impact. Damage from continuing exposure lasts
        // until the end of the tick, keeping the recovery delay at its maximum.
        let damage = impact + drowning_time * DROWNING_RATE + burning_time * SCORCH_DAMAGE_RATE;
        self.health = (self.health - damage).max(0.0);
        if self.health == 0.0 {
            return Some(VitalEvent::Exhausted);
        }
        if self.drowning || self.burning {
            self.recovery_delay = RECOVERY_DELAY;
            return event;
        }
        let delay = if impact > 0.0 {
            RECOVERY_DELAY
        } else {
            self.recovery_delay
        };
        self.recovery_delay = (delay - dt).max(0.0);
        if exposure.sheltered && !exposure.underwater && !exposure.scorching {
            let healing_time = (dt - delay).max(0.0);
            self.health = (self.health + healing_time * RECOVERY_RATE).min(MAX_HEALTH);
        }
        event
    }

    fn impact_damage(&mut self, exposure: Exposure) -> f64 {
        let was_grounded = std::mem::replace(&mut self.grounded, exposure.grounded);
        let speed = f64::from(exposure.airborne_vertical_speed);
        let descent = if speed.is_finite() { -speed } else { 0.0 };
        if exposure.grounded {
            let tracked = std::mem::take(&mut self.descent_speed);
            if was_grounded {
                return 0.0;
            }
            // Use the tracked descent when collision has already cleared Y velocity.
            let impact_speed = if descent == 0.0 && !exposure.underwater {
                tracked
            } else {
                descent
            };
            return (impact_speed - SAFE_LANDING_SPEED).max(0.0) * IMPACT_DAMAGE_PER_SPEED;
        }

        if exposure.underwater || descent < 0.0 {
            self.descent_speed = 0.0;
        } else {
            self.descent_speed = self.descent_speed.max(descent);
        }
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WATER: Exposure = Exposure {
        underwater: true,
        ..DRY
    };
    const CINDERS: Exposure = Exposure {
        scorching: true,
        ..DRY
    };
    const SHELTER: Exposure = Exposure {
        sheltered: true,
        ..DRY
    };
    const DRY: Exposure = Exposure {
        grounded: false,
        airborne_vertical_speed: 0.0,
        underwater: false,
        scorching: false,
        sheltered: false,
        flying: false,
    };

    fn close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}");
    }

    fn landing(speed: f32) -> Exposure {
        Exposure {
            grounded: true,
            airborne_vertical_speed: speed,
            ..DRY
        }
    }

    #[test]
    fn landings_use_collision_speed_and_only_damage_once() {
        let mut vitals = Vitals::default();
        assert_eq!(vitals.tick(0.01, landing(-8.2)), None);
        assert_eq!(vitals.health(), 1.0);

        vitals.tick(
            0.01,
            Exposure {
                airborne_vertical_speed: -13.0,
                ..DRY
            },
        );
        assert_eq!(vitals.tick(0.01, landing(-22.0)), Some(VitalEvent::Impact));
        close(vitals.health(), 0.6);
        assert_eq!(vitals.tick(0.01, landing(-22.0)), None);
        close(vitals.health(), 0.6);
    }

    #[test]
    fn tracked_descent_covers_zeroed_landings_and_clears_during_flight() {
        let mut vitals = Vitals::default();
        let falling = Exposure {
            airborne_vertical_speed: -20.0,
            ..DRY
        };
        assert_eq!(vitals.tick(0.5, falling), None);
        assert_eq!(vitals.tick(0.01, landing(0.0)), Some(VitalEvent::Impact));
        close(vitals.health(), 0.7);

        vitals.tick(0.5, falling);
        assert_eq!(vitals.tick(0.01, landing(-10.0)), None);
        vitals.tick(0.5, falling);
        vitals.tick(
            0.01,
            Exposure {
                flying: true,
                ..falling
            },
        );
        assert_eq!(vitals.tick(0.01, landing(0.0)), None);
        close(vitals.health(), 0.7);
    }

    #[test]
    fn flight_preserves_air_heat_and_recovery_delay() {
        let mut vitals = Vitals::default();
        vitals.tick(10.0, WATER);
        let hot_water = Exposure {
            scorching: true,
            ..WATER
        };
        vitals.tick(0.5, hot_water);

        assert_eq!(
            vitals.tick(
                30.0,
                Exposure {
                    flying: true,
                    ..hot_water
                }
            ),
            None
        );
        close(vitals.breath(), 1.5 / 12.0);
        assert_eq!(vitals.health(), 1.0);
        assert_eq!(vitals.tick(0.25, hot_water), None);
        assert_eq!(vitals.tick(1.0, hot_water), Some(VitalEvent::Cinders));
        close(vitals.health(), 0.75);

        vitals.tick(
            30.0,
            Exposure {
                flying: true,
                ..SHELTER
            },
        );
        close(vitals.breath(), 0.25 / 12.0);
        vitals.tick(3.75, SHELTER);
        close(vitals.health(), 0.75);
        vitals.tick(0.5, SHELTER);
        close(vitals.health(), 0.775);
    }

    #[test]
    fn rates_and_thresholds_are_stable_across_tick_sizes() {
        let mut coarse = Vitals::default();
        let mut fine = Vitals::default();
        for (seconds, exposure, health, breath) in [
            (13.25, WATER, 0.75, 0.0),
            (1.25, CINDERS, 0.625, 5.0 / 12.0),
            (5.5, SHELTER, 0.775, 1.0),
        ] {
            coarse.tick(seconds, exposure);
            for _ in 0..(seconds * 120.0) as u32 {
                fine.tick(1.0 / 120.0, exposure);
            }
            for vitals in [&coarse, &fine] {
                assert!(vitals.valid());
                close(vitals.health(), health);
                close(vitals.breath(), breath);
            }
        }
    }

    #[test]
    fn drowning_starts_at_empty_breath_and_recovery_requires_shelter() {
        let mut vitals = Vitals::default();
        let submerged_shelter = Exposure {
            underwater: true,
            ..SHELTER
        };
        assert_eq!(vitals.tick(12.0, submerged_shelter), None);
        assert_eq!(vitals.breath(), 0.0);
        assert_eq!(
            vitals.tick(1.0, submerged_shelter),
            Some(VitalEvent::Drowning)
        );
        assert_eq!(vitals.tick(1.0, submerged_shelter), None);
        close(vitals.health(), 0.6);

        vitals.tick(5.0, DRY);
        assert_eq!(vitals.breath(), 1.0);
        close(vitals.health(), 0.6);
        vitals.tick(4.0, SHELTER);
        assert_eq!(vitals.health(), 1.0);
    }

    #[test]
    fn lethal_hazards_emit_exhausted_once_until_safe_arrival() {
        for exposure in [WATER, CINDERS, landing(-38.0)] {
            let mut vitals = Vitals::default();
            assert_eq!(vitals.tick(20.0, exposure), Some(VitalEvent::Exhausted));
            assert_eq!(vitals.health(), 0.0);
            assert_eq!(vitals.tick(20.0, exposure), None);
            assert_eq!(vitals.tick(20.0, SHELTER), None);
            assert_eq!(vitals.health(), 0.0);

            vitals = Vitals::default();
            assert_eq!(vitals.health(), 1.0);
            assert_eq!(vitals.breath(), 1.0);
        }
    }

    #[test]
    fn saves_default_missing_fields_and_preserve_hazard_progress() {
        let mut vitals: Vitals = serde_json::from_str("{}").unwrap();
        assert!(vitals.valid());
        assert_eq!(vitals.health(), 1.0);
        assert_eq!(vitals.breath(), 1.0);

        vitals.tick(1.0, CINDERS);
        vitals.tick(1.0, WATER);
        let mut loaded: Vitals =
            serde_json::from_str(&serde_json::to_string(&vitals).unwrap()).unwrap();
        assert!(loaded.valid());
        close(loaded.breath(), 11.0 / 12.0);
        loaded.tick(3.0, SHELTER);
        close(loaded.health(), 0.9375);
        loaded.tick(1.0, SHELTER);
        assert_eq!(loaded.health(), 1.0);

        for json in [
            r#"{"health":101}"#,
            r#"{"air_seconds":-1}"#,
            r#"{"scorch_seconds":1}"#,
            r#"{"recovery_delay":5}"#,
        ] {
            assert!(!serde_json::from_str::<Vitals>(json).unwrap().valid());
        }
    }
}
