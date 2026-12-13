//! Core Robocode physics constants and helper functions.
//!
//! These values mirror the classic JVM implementation and should remain stable
//! so that higher layers (robot API, event dispatch, rendering) can trust a
//! deterministic simulation surface.

/// Maximum linear velocity a robot can reach in pixels per turn.
pub const MAX_VELOCITY: f64 = 8.0;
/// Maximum angular velocity for the robot body in degrees per turn when the
/// robot is stationary.
pub const MAX_TURN_RATE: f64 = 10.0;
/// Maximum angular velocity for the gun in degrees per turn.
pub const MAX_GUN_TURN_RATE: f64 = 20.0;
/// Maximum angular velocity for the radar in degrees per turn.
pub const MAX_RADAR_TURN_RATE: f64 = 45.0;
/// Forward acceleration per turn (pixels / turn²).
pub const ACCELERATION: f64 = 1.0;
/// Braking / reverse acceleration per turn (pixels / turn²).
pub const DECELERATION: f64 = 2.0;
/// Energy lost when colliding with another robot.
pub const ROBOT_HIT_DAMAGE: f64 = 0.6;
/// Bonus score awarded when ramming kills an opponent (mirrors JVM API).
pub const ROBOT_HIT_BONUS: f64 = 2.0 * ROBOT_HIT_DAMAGE;
/// Minimum fire power allowed by the engine.
pub const MIN_BULLET_POWER: f64 = 0.1;
/// Maximum fire power allowed by the engine.
pub const MAX_BULLET_POWER: f64 = 3.0;
/// Cooling rate for the gun heat in heat units per turn.
pub const GUN_COOLING_RATE: f64 = 0.1;
/// Default robot radius (half of the 36px square body in classic RoboCode).
pub const ROBOT_RADIUS: f64 = 18.0;
/// Bullet collision radius approximation.
pub const BULLET_RADIUS: f64 = 3.0;
/// Maximum distance at which the radar detects robots.
pub const RADAR_SCAN_RADIUS: f64 = 1200.0;
/// Natural epsilon used for floating point comparisons inside the physics core.
pub const EPSILON: f64 = 1e-9;

/// Returns the body turn rate allowed this turn for the provided velocity.
///
/// The faster a robot travels the slower it is allowed to rotate. This mirrors
/// the logic in the original game (`10 - 0.75 * |velocity|`).
pub fn body_turn_rate_for_velocity(velocity: f64) -> f64 {
    (MAX_TURN_RATE - 0.75 * velocity.abs()).max(0.0)
}

#[cfg(feature = "verus")]
use vstd::prelude::*;

/// Bullet speed in realistic mode, in pixels per turn, whatever the power.
pub const REALISTIC_BULLET_SPEED: f64 = 300.0;

/// How fast bullets fly (see `docs/robot-api.md`).
#[cfg_attr(feature = "verus", verus_verify)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulletMode {
    /// Fixed [`REALISTIC_BULLET_SPEED`]; a documented deviation from Robocode.
    Realistic,
    /// Robocode-identical: `20 - 3 * power`.
    Arcade,
}

// Manual, not derived: Verus-verified types avoid derives.
#[allow(clippy::derivable_impls)]
impl Default for BulletMode {
    fn default() -> Self {
        BulletMode::Realistic
    }
}

impl BulletMode {
    pub fn name(self) -> &'static str {
        match self {
            BulletMode::Realistic => "realistic",
            BulletMode::Arcade => "arcade",
        }
    }
}

impl std::fmt::Display for BulletMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::str::FromStr for BulletMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "realistic" => Ok(BulletMode::Realistic),
            "arcade" => Ok(BulletMode::Arcade),
            other => Err(format!(
                "unknown bullet mode {other:?} (expected realistic or arcade)"
            )),
        }
    }
}

/// Pixels per metre: the scale of the urban map and the 3D export.
pub const PX_PER_METRE: f64 = 4.0;
/// Turns per second of battle time: the viewer's default speed.
pub const TURNS_PER_SECOND: f64 = 30.0;
/// The realistic top speed in km/h: a main battle tank on a road.
pub const REALISTIC_TOP_SPEED_KMH: f64 = 70.0;
/// The highest custom top speed in km/h: classic Robocode's 8 px per turn.
pub const MAX_TOP_SPEED_KMH: f64 = 216.0;
/// The lowest custom top speed in km/h.
pub const MIN_TOP_SPEED_KMH: f64 = 1.0;

/// A speed in km/h as pixels per turn ([`PX_PER_METRE`], [`TURNS_PER_SECOND`]).
pub fn kmh_to_px_per_turn(kmh: f64) -> f64 {
    kmh / 3.6 * PX_PER_METRE / TURNS_PER_SECOND
}

/// How fast tanks may drive (see `docs/robot-api.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TankSpeed {
    /// Robocode-identical: [`MAX_VELOCITY`], 8 px per turn (216 km/h).
    Classic,
    /// [`REALISTIC_TOP_SPEED_KMH`]; a documented deviation from Robocode.
    Realistic,
    /// A top speed in km/h, from [`MIN_TOP_SPEED_KMH`] to [`MAX_TOP_SPEED_KMH`].
    Kmh(f64),
}

// Manual, not derived, like `BulletMode`.
#[allow(clippy::derivable_impls)]
impl Default for TankSpeed {
    fn default() -> Self {
        TankSpeed::Realistic
    }
}

impl TankSpeed {
    /// The top speed in km/h.
    pub fn kmh(self) -> f64 {
        match self {
            TankSpeed::Classic => MAX_TOP_SPEED_KMH,
            TankSpeed::Realistic => REALISTIC_TOP_SPEED_KMH,
            TankSpeed::Kmh(k) => k.clamp(MIN_TOP_SPEED_KMH, MAX_TOP_SPEED_KMH),
        }
    }

    /// The top speed in pixels per turn, at most [`MAX_VELOCITY`].
    pub fn top_speed(self) -> f64 {
        match self {
            TankSpeed::Classic => MAX_VELOCITY,
            other => kmh_to_px_per_turn(other.kmh()).min(MAX_VELOCITY),
        }
    }
}

impl std::fmt::Display for TankSpeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TankSpeed::Classic => f.write_str("classic"),
            TankSpeed::Realistic => f.write_str("realistic"),
            TankSpeed::Kmh(k) => write!(f, "{k}"),
        }
    }
}

impl std::str::FromStr for TankSpeed {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "classic" => Ok(TankSpeed::Classic),
            "realistic" => Ok(TankSpeed::Realistic),
            other => other
                .parse::<f64>()
                .ok()
                .filter(|k| (MIN_TOP_SPEED_KMH..=MAX_TOP_SPEED_KMH).contains(k))
                .map(TankSpeed::Kmh)
                .ok_or_else(|| {
                    format!(
                        "unknown tank speed {other:?} (expected classic, realistic or a top speed of 1 to 216 km/h)"
                    )
                }),
        }
    }
}

/// Converts bullet power to travel speed in pixels per turn.
pub fn bullet_speed(power: f64, mode: BulletMode) -> f64 {
    match mode {
        BulletMode::Realistic => REALISTIC_BULLET_SPEED,
        BulletMode::Arcade => 20.0 - 3.0 * power,
    }
}

/// Returns how much damage a hit bullet deals to the victim robot.
pub fn bullet_damage(power: f64) -> f64 {
    4.0 * power + 2.0 * (power - 1.0).max(0.0)
}

/// Bonus energy awarded to the shooter when their bullet hits an opponent.
pub fn bullet_hit_bonus(power: f64) -> f64 {
    3.0 * power
}

/// Heat generated on the gun when firing.
pub fn gun_heat_for_power(power: f64) -> f64 {
    1.0 + power / 5.0
}

/// Clamp bullet power into the legal range.
pub fn clamp_bullet_power(power: f64) -> f64 {
    power.clamp(MIN_BULLET_POWER, MAX_BULLET_POWER)
}

/// Damage inflicted when hitting a wall at the provided velocity.
pub fn wall_hit_damage(velocity: f64) -> f64 {
    (velocity.abs() / 2.0 - 1.0).max(0.0)
}

/// Maximum velocity that still allows the robot to decelerate to zero before it
/// runs out of the provided distance.
pub fn max_velocity_for_distance(distance: f64) -> f64 {
    if distance <= 0.0 {
        return 0.0;
    }
    ((2.0 * DECELERATION * distance).sqrt()).min(MAX_VELOCITY)
}
