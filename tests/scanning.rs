use robocode::physics::{BattleConfig, BattleState, RobotState};
use robocode::{Battlefield, Point, Rect, line_of_sight};

fn big_field() -> BattleConfig {
    BattleConfig {
        battlefield: Battlefield::new(2000.0, 2000.0),
        ..BattleConfig::default()
    }
}

/// Robot 0 at `a` with its radar sweeping from 0° by `sweep` degrees; robot 1 at `b`.
fn scan_once(
    a: Point,
    sweep: f64,
    b: Point,
) -> Vec<robocode::physics::ScannedRobot> {
    let mut scanner = RobotState::new(0, a);
    scanner.set_turn_radar_right(sweep);
    let target = RobotState::new(1, b);
    let mut battle = BattleState::new(big_field(), vec![scanner, target]);
    battle.step().scans.into_iter().filter(|s| s.scanner == 0).collect()
}

#[test]
fn radar_sweep_finds_robot_in_arc() {
    let a = Point::new(1000.0, 1000.0);
    let scans = scan_once(a, 45.0, a.translate(20.0, 200.0));
    assert_eq!(scans.len(), 1);
    let s = &scans[0];
    assert_eq!((s.scanner, s.target), (0, 1));
    assert!((s.bearing - 20.0).abs() < 1e-6, "bearing {}", s.bearing);
    assert!((s.distance - 200.0).abs() < 1e-6, "distance {}", s.distance);
    assert_eq!(s.energy, 100.0);
}

#[test]
fn robot_outside_arc_not_scanned() {
    let a = Point::new(1000.0, 1000.0);
    assert!(scan_once(a, 45.0, a.translate(90.0, 200.0)).is_empty());
}

#[test]
fn robot_beyond_radius_not_scanned() {
    let a = Point::new(300.0, 1500.0);
    assert!(scan_once(a, 45.0, a.translate(20.0, 1201.0)).is_empty());
    assert_eq!(scan_once(a, 45.0, a.translate(20.0, 1199.0)).len(), 1);
}

#[test]
fn stationary_radar_still_sees_robot_on_line() {
    let a = Point::new(1000.0, 1000.0);
    assert_eq!(scan_once(a, 0.0, a.translate(0.0, 300.0)).len(), 1);
}

#[test]
fn sweep_across_zero_finds_robot() {
    // Radar starts at 350° and turns right 20° to 10°; target at bearing 0°.
    let a = Point::new(1000.0, 1000.0);
    let mut scanner = RobotState::new(0, a);
    scanner.radar_heading = 350.0;
    scanner.set_turn_radar_right(20.0);
    let target = RobotState::new(1, a.translate(0.0, 300.0));
    let mut battle = BattleState::new(big_field(), vec![scanner, target]);
    assert_eq!(battle.step().scans.len(), 1);
}

#[test]
fn overlapping_robots_scan_without_nan() {
    let a = Point::new(1000.0, 1000.0);
    let scans = scan_once(a, 45.0, a);
    assert_eq!(scans.len(), 1);
    assert!(scans[0].bearing.is_finite());
    assert_eq!(scans[0].distance, 0.0);
}

#[test]
fn dead_robots_neither_scan_nor_are_scanned() {
    let a = Point::new(1000.0, 1000.0);
    let mut scanner = RobotState::new(0, a);
    scanner.set_turn_radar_right(45.0);
    let mut target = RobotState::new(1, a.translate(20.0, 200.0));
    target.kill();
    let mut battle =
        BattleState::new(big_field(), vec![scanner.clone(), target]);
    assert!(battle.step().scans.is_empty());

    scanner.kill();
    let alive = RobotState::new(1, a.translate(20.0, 200.0));
    let mut battle = BattleState::new(big_field(), vec![scanner, alive]);
    assert!(battle.step().scans.is_empty());
}

fn angle_to_point(from: Point, to: Point) -> f64 {
    (to.x - from.x).atan2(from.y - to.y).to_degrees().rem_euclid(360.0)
}

/// Both robots sweep their radar (20 deg, centred on the bearing) across the
/// other, with radar realism on; returns the (a sees b, b sees a) pair.
fn mutual_scan(a: Point, b: Point, buildings: Vec<Rect>) -> (bool, bool) {
    mutual_scan_with(a, b, buildings, true)
}

fn mutual_scan_with(
    a: Point,
    b: Point,
    buildings: Vec<Rect>,
    radar_realism: bool,
) -> (bool, bool) {
    let mut ra = RobotState::new(0, a);
    ra.radar_heading = (angle_to_point(a, b) - 10.0).rem_euclid(360.0);
    ra.set_turn_radar_right(20.0);
    let mut rb = RobotState::new(1, b);
    rb.radar_heading = (angle_to_point(b, a) - 10.0).rem_euclid(360.0);
    rb.set_turn_radar_right(20.0);
    let config = BattleConfig { radar_realism, ..big_field() };
    let mut battle = BattleState::new(config, vec![ra, rb]);
    battle.terrain.buildings = buildings;
    let scans = battle.step().scans;
    (
        scans.iter().any(|s| (s.scanner, s.target) == (0, 1)),
        scans.iter().any(|s| (s.scanner, s.target) == (1, 0)),
    )
}

#[test]
fn building_between_blocks_both_scans() {
    let (a, b) = (Point::new(200.0, 300.0), Point::new(600.0, 300.0));
    let wall = vec![Rect::new(380.0, 280.0, 40.0, 40.0)];
    assert_eq!(mutual_scan(a, b, wall), (false, false));
    assert_eq!(mutual_scan(a, b, vec![]), (true, true));
}

#[test]
fn diagonal_through_a_building_is_blocked() {
    let (a, b) = (Point::new(100.0, 100.0), Point::new(500.0, 500.0));
    let corner = Rect::new(300.0, 300.0, 50.0, 50.0);
    assert_eq!(mutual_scan(a, b, vec![corner]), (false, false));
    assert!(!line_of_sight(a, b, &[corner]));
    assert!(line_of_sight(a, b, &[]));
}

#[test]
fn building_off_the_line_does_not_block() {
    let (a, b) = (Point::new(100.0, 100.0), Point::new(500.0, 500.0));
    let off = Rect::new(330.0, 270.0, 50.0, 50.0);
    assert!(line_of_sight(a, b, &[off]));
    assert_eq!(mutual_scan(a, b, vec![off]), (true, true));
}

#[test]
fn grazing_a_corner_is_blocked() {
    // The line y = x touches each rectangle only at the single point (300,300):
    // one has its bottom-left corner there, the other its top-right corner.
    let (a, b) = (Point::new(100.0, 100.0), Point::new(500.0, 500.0));
    for corner in [
        Rect::new(300.0, 250.0, 50.0, 50.0),
        Rect::new(250.0, 300.0, 50.0, 50.0),
    ] {
        assert!(!line_of_sight(a, b, &[corner]), "{corner:?}");
        assert_eq!(mutual_scan(a, b, vec![corner]), (false, false));
    }
}

#[test]
fn without_radar_realism_buildings_do_not_block() {
    let (a, b) = (Point::new(200.0, 300.0), Point::new(600.0, 300.0));
    let wall = vec![Rect::new(380.0, 280.0, 40.0, 40.0)];
    assert_eq!(mutual_scan_with(a, b, wall, false), (true, true));
}

#[test]
fn radar_realism_is_off_by_default() {
    assert!(!BattleConfig::default().radar_realism);
}

#[test]
fn without_radar_realism_the_beam_ignores_buildings() {
    // A building right in front of the scanner: with realism the beam stops at
    // it, without it the beam reaches past it.
    let a = Point::new(1000.0, 1000.0);
    let wall = Rect::new(950.0, 900.0, 100.0, 20.0);
    let reach = |realism: bool| {
        let mut scanner = RobotState::new(0, a);
        scanner.set_turn_radar_right(10.0);
        let config = BattleConfig { radar_realism: realism, ..big_field() };
        let mut battle = BattleState::new(config, vec![scanner]);
        battle.terrain.buildings = vec![wall];
        battle.step();
        battle.robots[0]
            .beam
            .iter()
            .map(|p| ((p.x - a.x).powi(2) + (p.y - a.y).powi(2)).sqrt())
            .fold(0.0, f64::max)
    };
    assert!(reach(true) < 120.0, "with realism {}", reach(true));
    assert!(reach(false) > 1000.0, "without realism {}", reach(false));
}
