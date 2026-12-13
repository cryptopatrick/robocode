//! Tank speed: classic (8 px/turn), realistic (70 km/h) or a top speed in km/h.

use std::cell::RefCell;
use std::rc::Rc;

use robocode::api::{Commands, Robot, Status};
use robocode::physics::{BattleConfig, BattleState, RobotState};
use robocode::rules::{MAX_VELOCITY, kmh_to_px_per_turn};
use robocode::runner::Battle;
use robocode::{Point, TankSpeed, recording, roster};

fn config(tank_speed: TankSpeed) -> BattleConfig {
    BattleConfig { tank_speed, ..BattleConfig::default() }
}

/// The fastest a robot drives over 60 turns of `set_ahead(1000)`.
fn fastest(tank_speed: TankSpeed, own_cap: Option<f64>) -> f64 {
    let mut robot = RobotState::new(0, Point::new(400.0, 1900.0));
    robot.set_ahead(1000.0);
    if let Some(cap) = own_cap {
        robot.set_max_velocity(cap);
    }
    let mut battle = BattleState::new(
        BattleConfig {
            battlefield: robocode::Battlefield::new(800.0, 2000.0),
            ..config(tank_speed)
        },
        vec![robot],
    );
    (0..60)
        .map(|_| {
            battle.step();
            battle.robots[0].velocity.abs()
        })
        .fold(0.0, f64::max)
}

#[test]
fn realistic_is_the_default() {
    assert_eq!(BattleConfig::default().tank_speed, TankSpeed::Realistic);
    assert_eq!(TankSpeed::default(), TankSpeed::Realistic);
}

#[test]
fn top_speeds() {
    assert_eq!(TankSpeed::Classic.top_speed(), MAX_VELOCITY);
    assert_eq!(TankSpeed::Classic.kmh(), 216.0);
    // 70 km/h = 19.44 m/s = 0.648 m a turn = 2.59 px a turn at 4 px/m
    assert!(
        (TankSpeed::Realistic.top_speed() - 70.0 / 108.0 * 4.0).abs() < 1e-12
    );
    assert!(
        (TankSpeed::Kmh(100.0).top_speed() - kmh_to_px_per_turn(100.0)).abs()
            < 1e-12
    );
    // 216 km/h is exactly classic's 8 px a turn
    assert!((kmh_to_px_per_turn(216.0) - MAX_VELOCITY).abs() < 1e-12);
}

#[test]
fn parses_names_and_kmh() {
    assert_eq!("classic".parse::<TankSpeed>(), Ok(TankSpeed::Classic));
    assert_eq!("realistic".parse::<TankSpeed>(), Ok(TankSpeed::Realistic));
    assert_eq!("100".parse::<TankSpeed>(), Ok(TankSpeed::Kmh(100.0)));
    assert_eq!("42.5".parse::<TankSpeed>(), Ok(TankSpeed::Kmh(42.5)));
    for bad in ["fast", "0", "0.5", "217", "-10", "NaN", ""] {
        let err = bad.parse::<TankSpeed>().unwrap_err();
        assert!(err.contains("1 to 216 km/h"), "{bad}: {err}");
    }
}

#[test]
fn display_round_trips() {
    for s in [TankSpeed::Classic, TankSpeed::Realistic, TankSpeed::Kmh(42.5)] {
        assert_eq!(s.to_string().parse::<TankSpeed>(), Ok(s));
    }
}

#[test]
fn tanks_never_exceed_the_top_speed_and_reach_it() {
    for s in [TankSpeed::Classic, TankSpeed::Realistic, TankSpeed::Kmh(100.0)]
    {
        let top = fastest(s, None);
        assert!(
            (top - s.top_speed()).abs() < 1e-9,
            "{s}: fastest {top}, top {}",
            s.top_speed()
        );
    }
}

#[test]
fn a_robots_own_cap_still_applies_below_the_top_speed() {
    assert!((fastest(TankSpeed::Realistic, Some(1.5)) - 1.5).abs() < 1e-9);
    // a cap above the top speed changes nothing
    let top = TankSpeed::Realistic.top_speed();
    assert!((fastest(TankSpeed::Realistic, Some(6.0)) - top).abs() < 1e-9);
}

// Within 2 px, as in classic (the turn-by-turn speed profile overshoots a little).
#[test]
fn a_robot_still_stops_where_it_was_told() {
    let mut robot = RobotState::new(0, Point::new(400.0, 300.0));
    robot.set_ahead(100.0);
    let mut battle =
        BattleState::new(config(TankSpeed::Realistic), vec![robot]);
    for _ in 0..80 {
        battle.step();
    }
    let robot = &battle.robots[0];
    assert!(robot.control.distance_remaining.abs() < 0.1);
    assert!(
        (300.0 - robot.position.y - 100.0).abs() < 2.0,
        "at {}",
        robot.position.y
    );
    assert_eq!(robot.velocity, 0.0);
}

struct Watcher(Rc<RefCell<Vec<f64>>>);

impl Robot for Watcher {
    fn name(&self) -> &str {
        "Watcher"
    }
    fn run(&mut self, status: &Status, _cmd: &mut Commands) {
        self.0.borrow_mut().push(status.top_speed);
    }
}

#[test]
fn robots_see_the_top_speed() {
    for s in [TankSpeed::Classic, TankSpeed::Realistic, TankSpeed::Kmh(30.0)] {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let robots: Vec<Box<dyn Robot>> = vec![
            Box::new(Watcher(seen.clone())),
            roster::built_in("SittingDuck").unwrap(),
        ];
        let mut battle =
            Battle::new(config(s), &roster::spawns(2, 800.0, 600.0), robots);
        battle.step();
        assert_eq!(seen.borrow().first(), Some(&s.top_speed()));
    }
}

#[test]
fn the_header_records_the_tank_speed() {
    let header = |s| {
        let robots = vec![
            roster::built_in("SittingDuck").unwrap(),
            roster::built_in("SittingDuck").unwrap(),
        ];
        recording::header_json(&Battle::new(
            config(s),
            &roster::spawns(2, 800.0, 600.0),
            robots,
        ))
    };
    assert!(
        header(TankSpeed::Realistic).contains(r#","tank_speed":"realistic""#)
    );
    assert!(header(TankSpeed::Classic).contains(r#","tank_speed":"classic""#));
    let custom = header(TankSpeed::Kmh(100.0));
    assert!(
        custom.contains(r#","tank_speed":100"#)
            && !custom.contains(r#""tank_speed":"100"#),
        "{custom}"
    );
    assert!(header(TankSpeed::Kmh(42.5)).contains(r#","tank_speed":42.5"#));
}
