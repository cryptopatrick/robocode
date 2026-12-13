use crate::geometry::{
    Battlefield, Point, angle_to_point, distance_squared, line_of_sight,
    normalize_relative_angle,
};
use crate::geometry::{Ratio, Rect};
use crate::physics::bullet::BulletState;
use crate::physics::events::{
    BulletFired, BulletHitBullet, BulletHitObstacle, BulletImpact,
    BulletMissed, RobotCollision, ScannedRobot, TurnEvents, WallCollision,
};
use crate::physics::radar::radar_beam;
use crate::physics::robot::{RobotId, RobotState, TurretMode};
use crate::physics::snapshot::{RobotSnapshot, TurnSnapshot};
use crate::rules::{self, EPSILON};
use crate::terrain::Terrain;

#[derive(Debug, Clone, Copy)]
pub struct BattleConfig {
    pub battlefield: Battlefield,
    pub gun_cooling_rate: f64,
    pub bullet_mode: rules::BulletMode,
    /// Buildings block the radar (centre-line rule). Off by default: the radar
    /// sees through buildings, as in Robocode. Does nothing without buildings.
    pub radar_realism: bool,
    /// How fast tanks may drive. Realistic (70 km/h) by default.
    pub tank_speed: rules::TankSpeed,
}

impl Default for BattleConfig {
    fn default() -> Self {
        Self {
            battlefield: Battlefield::from_ratio(Ratio::R4x3),
            gun_cooling_rate: rules::GUN_COOLING_RATE,
            bullet_mode: rules::BulletMode::default(),
            radar_realism: false,
            tank_speed: rules::TankSpeed::default(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SpawnSpec {
    pub id: RobotId,
    pub position: Point,
    pub heading: f64,
}

impl SpawnSpec {
    pub fn new(id: RobotId, x: f64, y: f64, heading: f64) -> Self {
        Self { id, position: Point::new(x, y), heading }
    }
}

pub struct BattleState {
    pub config: BattleConfig,
    pub turn: u64,
    pub robots: Vec<RobotState>,
    pub bullets: Vec<BulletState>,
    /// Buildings block robots and bullets; roads are display only. Empty by default.
    pub terrain: Terrain,
    next_bullet_id: u64,
}

impl BattleState {
    pub fn new(config: BattleConfig, robots: Vec<RobotState>) -> Self {
        Self {
            config,
            turn: 0,
            robots,
            bullets: Vec::new(),
            terrain: Terrain::default(),
            next_bullet_id: 0,
        }
    }

    pub fn from_spawns(config: BattleConfig, spawns: &[SpawnSpec]) -> Self {
        let mut robots = Vec::with_capacity(spawns.len());
        for spawn in spawns {
            let mut robot = RobotState::new(spawn.id, spawn.position);
            robot.heading = spawn.heading;
            robots.push(robot);
        }
        Self::new(config, robots)
    }

    pub fn step(&mut self) -> TurnEvents {
        self.turn += 1;
        let mut events = TurnEvents::default();
        for robot in &mut self.robots {
            if robot.alive {
                robot.cool_gun(self.config.gun_cooling_rate);
            }
        }

        for idx in 0..self.robots.len() {
            if self.robots[idx].alive {
                apply_turns(&mut self.robots[idx]);
            }
        }

        for idx in 0..self.robots.len() {
            if self.robots[idx].alive {
                let wall_collision = apply_movement(
                    &mut self.robots[idx],
                    self.config.battlefield,
                    &self.terrain.buildings,
                    self.config.tank_speed.top_speed(),
                );
                if wall_collision {
                    let id = self.robots[idx].id;
                    events.wall_collisions.push(WallCollision {
                        robot_id: id,
                        position: self.robots[idx].position,
                    });
                }
            }
        }

        self.check_robot_collisions(&mut events);
        self.scan(&mut events);
        self.handle_firing(&mut events);
        self.apply_bullets(&mut events);
        self.process_deaths(&mut events);

        events
    }

    pub fn snapshot<S: Into<String>>(
        &self,
        battle_id: S,
        events: &TurnEvents,
    ) -> TurnSnapshot {
        TurnSnapshot {
            battle_id: battle_id.into(),
            turn: self.turn,
            config: (&self.config).into(),
            robots: self
                .robots
                .iter()
                .map(|r| {
                    let mut snap = RobotSnapshot::from(r);
                    if !self.terrain.buildings.is_empty() {
                        snap.beam = Some(r.beam.clone());
                    }
                    snap
                })
                .collect(),
            bullets: self.bullets.iter().map(Into::into).collect(),
            events: events.into(),
        }
    }

    fn handle_firing(&mut self, events: &mut TurnEvents) {
        for idx in 0..self.robots.len() {
            let fire_request = {
                let robot = &mut self.robots[idx];
                if !robot.alive || robot.gun_heat > 0.0 || robot.energy <= 0.0
                {
                    robot.control.fire_power = None;
                    None
                } else if let Some(raw_power) = robot.control.fire_power.take()
                {
                    let available_power = raw_power.min(robot.energy);
                    if available_power < rules::MIN_BULLET_POWER {
                        None
                    } else {
                        let power = rules::clamp_bullet_power(available_power);
                        robot.energy -= power;
                        robot.gun_heat += rules::gun_heat_for_power(power);
                        Some((
                            robot.id,
                            robot.position,
                            robot.gun_heading,
                            power,
                        ))
                    }
                } else {
                    None
                }
            };

            if let Some((robot_id, position, heading, power)) = fire_request {
                let bullet_id = self.next_bullet_id();
                let bullet = BulletState::new(
                    bullet_id,
                    robot_id,
                    position,
                    heading,
                    power,
                    self.config.bullet_mode,
                );
                self.bullets.push(bullet);
                events.bullet_fired.push(BulletFired {
                    shooter: robot_id,
                    bullet_id,
                    power,
                });
            }
        }
    }

    fn apply_bullets(&mut self, events: &mut TurnEvents) {
        for bullet in self.bullets.iter_mut().filter(|b| b.alive) {
            bullet.advance();
        }
        // Realistic bullets cross up to 300 px a turn, so they stop at the
        // first thing on their path. Arcade keeps Robocode's order (buildings,
        // bullets, then robots at the bullet's end point), which the 0.5.0
        // fixture and the snapshots pin byte for byte.
        if self.config.bullet_mode == rules::BulletMode::Realistic {
            self.apply_bullets_earliest_contact(events);
            return;
        }

        // Buildings absorb bullets on the path they cross this turn.
        for bullet in self.bullets.iter_mut().filter(|b| b.alive) {
            let absorbed = self.terrain.buildings.iter().any(|b| {
                b.first_contact(bullet.previous_position, bullet.position)
                    .is_some()
            });
            if absorbed {
                events.bullet_hit_obstacles.push(BulletHitObstacle {
                    bullet_id: bullet.id,
                    owner: bullet.owner_id,
                    power: bullet.power,
                    position: bullet.position,
                });
                bullet.alive = false;
            }
        }

        // Bullet on bullet (Java `BulletPeer.checkBulletCollision`): two bullets
        // whose paths this turn cross destroy each other.
        for i in 0..self.bullets.len() {
            for j in (i + 1)..self.bullets.len() {
                let (a, b) = (&self.bullets[i], &self.bullets[j]);
                if a.alive
                    && b.alive
                    && segments_intersect(
                        a.previous_position,
                        a.position,
                        b.previous_position,
                        b.position,
                    )
                {
                    events.bullet_hit_bullets.push(BulletHitBullet {
                        bullet_id: a.id,
                        owner: a.owner_id,
                        power: a.power,
                        other_bullet_id: b.id,
                        other_owner: b.owner_id,
                        other_power: b.power,
                    });
                    self.bullets[i].alive = false;
                    self.bullets[j].alive = false;
                }
            }
        }

        for bullet in &mut self.bullets {
            if !bullet.alive {
                continue;
            }
            let mut hit_victim = None;
            for robot in &mut self.robots {
                if !robot.alive || robot.id == bullet.owner_id {
                    continue;
                }
                let collision_radius = robot.radius + rules::BULLET_RADIUS;
                if distance_squared(robot.position, bullet.position)
                    <= collision_radius * collision_radius
                {
                    hit_victim = Some(robot.id);
                    apply_bullet_damage(robot, bullet.power);
                    events.bullet_hits.push(BulletImpact {
                        shooter: bullet.owner_id,
                        victim: robot.id,
                        bullet_id: bullet.id,
                        power: bullet.power,
                    });
                    if let Some(shooter) = self
                        .robots
                        .iter_mut()
                        .find(|r| r.id == bullet.owner_id && r.alive)
                    {
                        shooter.energy +=
                            rules::bullet_hit_bonus(bullet.power);
                    }
                    break;
                }
            }
            if hit_victim.is_some() {
                bullet.alive = false;
                continue;
            }
            if !is_within_field(bullet.position, self.config.battlefield) {
                bullet.alive = false;
                events.bullet_misses.push(BulletMissed {
                    shooter: bullet.owner_id,
                    bullet_id: bullet.id,
                    power: bullet.power,
                });
            }
        }

        self.bullets.retain(|b| b.alive);
    }

    /// Realistic mode: each bullet's outcome this turn is whatever it meets
    /// first along `previous_position -> position`: a building, a robot
    /// circle (`robot.radius + BULLET_RADIUS`, as in arcade; never its
    /// owner) or another bullet's path. On a tie the robot wins. Leaving the
    /// field is checked last.
    fn apply_bullets_earliest_contact(&mut self, events: &mut TurnEvents) {
        #[derive(Clone, Copy)]
        enum Contact {
            Building,
            Robot(usize),
        }
        // Earliest building or robot contact per bullet, as a path fraction.
        let mut first: Vec<Option<(f64, Contact)>> =
            Vec::with_capacity(self.bullets.len());
        for bullet in &self.bullets {
            if !bullet.alive {
                first.push(None);
                continue;
            }
            let (from, to) = (bullet.previous_position, bullet.position);
            let building = self
                .terrain
                .buildings
                .iter()
                .filter_map(|b| b.first_contact(from, to))
                .min_by(f64::total_cmp);
            let robot = self
                .robots
                .iter()
                .enumerate()
                .filter(|(_, r)| r.alive && r.id != bullet.owner_id)
                .filter_map(|(i, r)| {
                    segment_circle_contact(
                        from,
                        to,
                        r.position,
                        // The same hit radius as arcade's end-point check.
                        r.radius + rules::BULLET_RADIUS,
                    )
                    .map(|t| (t, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            first.push(match (building, robot) {
                (Some(tb), Some((tr, i))) if tr <= tb => {
                    Some((tr, Contact::Robot(i)))
                }
                (Some(tb), _) => Some((tb, Contact::Building)),
                (None, Some((tr, i))) => Some((tr, Contact::Robot(i))),
                (None, None) => None,
            });
        }
        let limit =
            |c: &Option<(f64, Contact)>| c.map_or(f64::INFINITY, |c| c.0);

        // Bullet on bullet, when both paths cross before either bullet meets
        // a building or a robot (a robot wins a tie).
        for i in 0..self.bullets.len() {
            for j in (i + 1)..self.bullets.len() {
                let (a, b) = (&self.bullets[i], &self.bullets[j]);
                if !(a.alive && b.alive) {
                    continue;
                }
                let Some((ta, tb)) = segment_intersection(
                    a.previous_position,
                    a.position,
                    b.previous_position,
                    b.position,
                ) else {
                    continue;
                };
                if ta >= limit(&first[i]) || tb >= limit(&first[j]) {
                    continue;
                }
                events.bullet_hit_bullets.push(BulletHitBullet {
                    bullet_id: a.id,
                    owner: a.owner_id,
                    power: a.power,
                    other_bullet_id: b.id,
                    other_owner: b.owner_id,
                    other_power: b.power,
                });
                for k in [i, j] {
                    let t = if k == i { ta } else { tb };
                    let bullet = &mut self.bullets[k];
                    bullet.position =
                        lerp(bullet.previous_position, bullet.position, t);
                    bullet.alive = false;
                }
            }
        }

        for (k, contact) in first.into_iter().enumerate() {
            let bullet = &mut self.bullets[k];
            if !bullet.alive {
                continue;
            }
            match contact {
                Some((t, Contact::Robot(i))) => {
                    bullet.position =
                        lerp(bullet.previous_position, bullet.position, t);
                    bullet.alive = false;
                    let robot = &mut self.robots[i];
                    apply_bullet_damage(robot, bullet.power);
                    events.bullet_hits.push(BulletImpact {
                        shooter: bullet.owner_id,
                        victim: robot.id,
                        bullet_id: bullet.id,
                        power: bullet.power,
                    });
                    if let Some(shooter) = self
                        .robots
                        .iter_mut()
                        .find(|r| r.id == bullet.owner_id && r.alive)
                    {
                        shooter.energy +=
                            rules::bullet_hit_bonus(bullet.power);
                    }
                }
                Some((t, Contact::Building)) => {
                    bullet.position =
                        lerp(bullet.previous_position, bullet.position, t);
                    bullet.alive = false;
                    events.bullet_hit_obstacles.push(BulletHitObstacle {
                        bullet_id: bullet.id,
                        owner: bullet.owner_id,
                        power: bullet.power,
                        position: bullet.position,
                    });
                }
                None => {
                    if !is_within_field(
                        bullet.position,
                        self.config.battlefield,
                    ) {
                        bullet.alive = false;
                        events.bullet_misses.push(BulletMissed {
                            shooter: bullet.owner_id,
                            bullet_id: bullet.id,
                            power: bullet.power,
                        });
                    }
                }
            }
        }

        self.bullets.retain(|b| b.alive);
    }

    /// Robot-robot collisions, after movement and walls (Java
    /// `RobotPeer.checkRobotCollision`). Two living robots collide when their
    /// 36×36 bounding boxes overlap. A robot moving toward the other is at
    /// fault: it stops, its move this turn is undone, and both lose
    /// `ROBOT_HIT_DAMAGE`.
    fn check_robot_collisions(&mut self, events: &mut TurnEvents) {
        for i in 0..self.robots.len() {
            self.robots[i].in_collision = false;
            if !self.robots[i].alive {
                continue;
            }
            for j in 0..self.robots.len() {
                if i == j || !self.robots[j].alive {
                    continue;
                }
                let (a, b) = (&self.robots[i], &self.robots[j]);
                let size = a.radius + b.radius;
                let overlap = (a.position.x - b.position.x).abs() < size
                    && (a.position.y - b.position.y).abs() < size;
                if !overlap {
                    continue;
                }
                let bearing = normalize_relative_angle(
                    angle_to_point(a.position, b.position) - a.heading,
                );
                let toward =
                    (a.velocity > 0.0 && bearing > -90.0 && bearing < 90.0)
                        || (a.velocity < 0.0
                            && (bearing < -90.0 || bearing > 90.0));
                if !toward {
                    continue;
                }
                let (id_a, id_b) = (a.id, b.id);
                let robot = &mut self.robots[i];
                robot.position =
                    robot.position.translate(robot.heading, -robot.velocity);
                robot.velocity = 0.0;
                robot.control.distance_remaining = 0.0;
                robot.in_collision = true;
                robot.energy -= rules::ROBOT_HIT_DAMAGE;
                self.robots[j].energy -= rules::ROBOT_HIT_DAMAGE;
                events.robot_collisions.push(RobotCollision {
                    robot_id: id_a,
                    other_robot_id: id_b,
                    at_fault: true,
                });
                events.robot_collisions.push(RobotCollision {
                    robot_id: id_b,
                    other_robot_id: id_a,
                    at_fault: false,
                });
            }
        }
    }

    /// Radar scan: each living robot detects every other living robot within
    /// [`rules::RADAR_SCAN_RADIUS`] whose body overlaps the arc its radar swept
    /// this turn. Simplification of Java's arc/bounding-box test: the body is
    /// treated as a circle of the robot's radius. With
    /// [`BattleConfig::radar_realism`] the centre-line rule applies: the scan
    /// also needs a clear line of sight between the two robots' centres, so any
    /// building touching that segment (even a grazed corner) blocks it, and the
    /// recorded beam is cut off at buildings too.
    fn scan(&mut self, events: &mut TurnEvents) {
        let with_beams = !self.terrain.buildings.is_empty();
        let blockers: &[Rect] = if self.config.radar_realism {
            &self.terrain.buildings
        } else {
            &[]
        };
        let mut beams = Vec::new();
        for a in &self.robots {
            if !a.alive {
                if with_beams {
                    beams.push(Vec::new());
                }
                continue;
            }
            let sweep = normalize_relative_angle(
                a.radar_heading - a.last_radar_heading,
            );
            if with_beams {
                beams.push(radar_beam(
                    a.position,
                    a.last_radar_heading,
                    sweep,
                    blockers,
                    &self.config.battlefield,
                ));
            }
            for b in &self.robots {
                if b.id == a.id || !b.alive {
                    continue;
                }
                let distance = distance_squared(a.position, b.position).sqrt();
                if distance > rules::RADAR_SCAN_RADIUS {
                    continue;
                }
                let bearing = angle_to_point(a.position, b.position);
                let half_width = if distance < b.radius {
                    180.0
                } else {
                    (b.radius / distance).min(1.0).asin().to_degrees()
                };
                let rel =
                    normalize_relative_angle(bearing - a.last_radar_heading);
                if arc_overlaps(sweep, rel, half_width)
                    && line_of_sight(a.position, b.position, blockers)
                {
                    events.scans.push(ScannedRobot {
                        scanner: a.id,
                        target: b.id,
                        bearing,
                        distance,
                        energy: b.energy,
                        heading: b.heading,
                        velocity: b.velocity,
                    });
                }
            }
        }
        events.scans.sort_by_key(|s| (s.scanner, s.target));
        for (robot, beam) in self.robots.iter_mut().zip(beams) {
            robot.beam = beam;
        }
    }

    fn process_deaths(&mut self, events: &mut TurnEvents) {
        for robot in &mut self.robots {
            if robot.alive && robot.energy <= 0.0 {
                robot.kill();
                events.robot_deaths.push(robot.id);
            }
        }
    }

    fn next_bullet_id(&mut self) -> u64 {
        let id = self.next_bullet_id;
        self.next_bullet_id += 1;
        id
    }
}

fn apply_turns(robot: &mut RobotState) {
    robot.last_radar_heading = robot.radar_heading;
    if !robot.alive {
        robot.control.turn_remaining = 0.0;
        robot.control.gun_turn_remaining = 0.0;
        robot.control.radar_turn_remaining = 0.0;
        return;
    }
    let java = robot.turret.mode == TurretMode::Java;

    // Body. Like Java, a robot that collided last turn doesn't turn.
    if !robot.in_collision {
        let body_limit = rules::body_turn_rate_for_velocity(robot.velocity)
            .min(robot.control.max_turn_rate);
        let applied = clamp_turn(robot.control.turn_remaining, body_limit);
        robot.apply_absolute_heading(applied);
        robot.control.turn_remaining =
            settle(robot.control.turn_remaining - applied);
        if java {
            robot.apply_gun_heading(applied);
            robot.apply_radar_heading(applied);
            if robot.turret.adjust_gun_for_body {
                robot.control.gun_turn_remaining -= applied;
            }
            if robot.turret.adjust_radar_for_body {
                robot.control.radar_turn_remaining -= applied;
            }
        }
    }

    // Gun.
    let gun_applied =
        clamp_turn(robot.control.gun_turn_remaining, rules::MAX_GUN_TURN_RATE);
    robot.apply_gun_heading(gun_applied);
    robot.control.gun_turn_remaining =
        settle(robot.control.gun_turn_remaining - gun_applied);
    if java {
        robot.apply_radar_heading(gun_applied);
        if robot.turret.adjust_radar_for_gun {
            robot.control.radar_turn_remaining -= gun_applied;
        }
    }

    // Radar.
    let radar_applied = clamp_turn(
        robot.control.radar_turn_remaining,
        rules::MAX_RADAR_TURN_RATE,
    );
    robot.apply_radar_heading(radar_applied);
    robot.control.radar_turn_remaining =
        settle(robot.control.radar_turn_remaining - radar_applied);
}

/// Snaps float residue in a remaining turn to exactly 0.
fn settle(remaining: f64) -> f64 {
    if remaining.abs() < EPSILON { 0.0 } else { remaining }
}

fn clamp_turn(requested: f64, limit: f64) -> f64 {
    requested.clamp(-limit, limit)
}

fn apply_movement(
    robot: &mut RobotState,
    battlefield: Battlefield,
    buildings: &[Rect],
    top_speed: f64,
) -> bool {
    if !robot.alive {
        robot.velocity = 0.0;
        robot.control.distance_remaining = 0.0;
        return false;
    }
    // The robot's own cap (`set_max_velocity`), within the battle's top speed.
    let cap = robot.control.max_velocity.min(top_speed);
    let desired_velocity =
        desired_velocity(robot.control.distance_remaining).clamp(-cap, cap);
    robot.velocity = adjust_velocity(robot.velocity, desired_velocity);
    let previous_distance = robot.control.distance_remaining;
    let travel = robot.velocity;
    let from = robot.position;
    robot.position = robot.position.translate(robot.heading, travel);
    robot.control.distance_remaining -= travel;
    if previous_distance.signum() != robot.control.distance_remaining.signum()
        && robot.control.distance_remaining.abs() < rules::MAX_VELOCITY
    {
        robot.control.distance_remaining = 0.0;
    }

    // A building stops the robot at its face. No damage: only walls hurt.
    let blocked = buildings
        .iter()
        .filter_map(|b| {
            b.grow(robot.radius).first_contact(from, robot.position)
        })
        .fold(None, |best: Option<f64>, t| Some(best.map_or(t, |b| b.min(t))));
    if let Some(t) = blocked {
        robot.position = Point::new(
            from.x + (robot.position.x - from.x) * t,
            from.y + (robot.position.y - from.y) * t,
        );
        robot.velocity = 0.0;
        robot.control.distance_remaining = 0.0;
        return false;
    }

    let (clamped, collided) =
        battlefield.clamp_point(robot.position, robot.radius);
    robot.position = clamped;
    if collided {
        let damage = robot.velocity.abs() * 0.5 + 1.0;
        robot.energy -= damage;
        robot.velocity = 0.0;
        robot.control.distance_remaining = 0.0;
        return true;
    }
    false
}

fn desired_velocity(distance_remaining: f64) -> f64 {
    if distance_remaining.abs() < EPSILON {
        return 0.0;
    }
    let direction = distance_remaining.signum();
    let max_vel = rules::max_velocity_for_distance(distance_remaining.abs());
    direction * max_vel
}

fn adjust_velocity(current: f64, desired: f64) -> f64 {
    if (desired - current).abs() <= EPSILON {
        return desired;
    }
    if current == 0.0 {
        let delta = desired.clamp(-rules::ACCELERATION, rules::ACCELERATION);
        return delta;
    }
    let same_direction = current.signum() == desired.signum();
    let increasing_speed = desired.abs() > current.abs();
    let rate = if same_direction && increasing_speed {
        rules::ACCELERATION
    } else {
        rules::DECELERATION
    };
    if desired > current {
        (current + rate)
            .min(desired)
            .clamp(-rules::MAX_VELOCITY, rules::MAX_VELOCITY)
    } else {
        (current - rate)
            .max(desired)
            .clamp(-rules::MAX_VELOCITY, rules::MAX_VELOCITY)
    }
}

fn apply_bullet_damage(robot: &mut RobotState, power: f64) {
    let damage = rules::bullet_damage(power);
    robot.energy -= damage;
}

fn is_within_field(point: Point, battlefield: Battlefield) -> bool {
    point.x >= -50.0
        && point.x <= battlefield.width + 50.0
        && point.y >= -50.0
        && point.y <= battlefield.height + 50.0
}

/// Whether the interval `[rel - half_width, rel + half_width]` (degrees,
/// relative to the arc start) overlaps the arc from 0 to `sweep`.
fn arc_overlaps(sweep: f64, rel: f64, half_width: f64) -> bool {
    if half_width >= 180.0 {
        return true;
    }
    let (lo, hi) = if sweep >= 0.0 { (0.0, sweep) } else { (sweep, 0.0) };
    [rel - 360.0, rel, rel + 360.0]
        .iter()
        .any(|r| r + half_width >= lo && r - half_width <= hi)
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// First fraction `t` in `[0, 1]` at which the segment `from -> to` is within
/// `radius` of `center` (0 when it starts inside).
fn segment_circle_contact(
    from: Point,
    to: Point,
    center: Point,
    radius: f64,
) -> Option<f64> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let (fx, fy) = (from.x - center.x, from.y - center.y);
    let c = fx * fx + fy * fy - radius * radius;
    if c <= 0.0 {
        return Some(0.0);
    }
    let a = dx * dx + dy * dy;
    if a <= EPSILON {
        return None;
    }
    let b = 2.0 * (fx * dx + fy * dy);
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let t = (-b - disc.sqrt()) / (2.0 * a);
    (0.0..=1.0).contains(&t).then_some(t)
}

/// Where two segments cross, as fractions along each; `None` if they don't
/// (parallel segments count as not crossing).
fn segment_intersection(
    p1: Point,
    p2: Point,
    q1: Point,
    q2: Point,
) -> Option<(f64, f64)> {
    let r = (p2.x - p1.x, p2.y - p1.y);
    let s = (q2.x - q1.x, q2.y - q1.y);
    let denom = r.0 * s.1 - r.1 * s.0;
    if denom.abs() <= EPSILON {
        return None;
    }
    let qp = (q1.x - p1.x, q1.y - p1.y);
    let t = (qp.0 * s.1 - qp.1 * s.0) / denom;
    let u = (qp.0 * r.1 - qp.1 * r.0) / denom;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// Whether segments p1–p2 and q1–q2 intersect (touching counts, like Java's
/// `Line2D.intersectsLine`).
fn segments_intersect(p1: Point, p2: Point, q1: Point, q2: Point) -> bool {
    fn cross(o: Point, a: Point, b: Point) -> f64 {
        (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
    }
    fn on_segment(a: Point, b: Point, p: Point) -> bool {
        p.x >= a.x.min(b.x)
            && p.x <= a.x.max(b.x)
            && p.y >= a.y.min(b.y)
            && p.y <= a.y.max(b.y)
    }
    let d1 = cross(q1, q2, p1);
    let d2 = cross(q1, q2, p2);
    let d3 = cross(p1, p2, q1);
    let d4 = cross(p1, p2, q2);
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    (d1 == 0.0 && on_segment(q1, q2, p1))
        || (d2 == 0.0 && on_segment(q1, q2, p2))
        || (d3 == 0.0 && on_segment(p1, p2, q1))
        || (d4 == 0.0 && on_segment(p1, p2, q2))
}
