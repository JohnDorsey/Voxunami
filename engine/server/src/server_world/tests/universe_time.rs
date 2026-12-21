//! A world whose date is set (`docs/specs/time-warp-spec.md`): the planets go by the sky date and ships round their orbits by the elapsed time, what a planet carries goes with
//! it, and a ship that leaves a planet's sphere starts from where the planet is at the sky date.

use super::coasting_ships::{PULL, orbit_of, rail_of, ship_at, space};
use super::exit_ships::{
    PLANET_DISTANCE, PLANET_MASS, STAR_MASS, a_ship_round, a_ship_that_goes_out_of_the_sphere,
    a_star_and_a_planet, circular_speed, position_of, the_sphere_of,
};
use super::*;
use world_storage::rail::{Centre, Spin};

/// Where the second grid is from the first, in voxels.
fn apart(world: &ServerWorld, from: GridId, to: GridId) -> [f64; 3] {
    position_of(world, from)
        .displacement_to(position_of(world, to))
        .in_voxels()
}

fn length(vector: [f64; 3]) -> f64 {
    libm::sqrt(vector.iter().map(|part| part * part).sum())
}

fn difference(first: [f64; 3], second: [f64; 3]) -> f64 {
    length([0, 1, 2].map(|axis| first[axis] - second[axis]))
}

/// A tick of 20 a second in which nothing but the rails happens. (Not by `set_clock`, which would put the date back with it.)
fn pass_a_tick(world: &mut ServerWorld) {
    world.data.advance_clock(1);
    world.apply_rails(20);
}

#[test]
fn a_date_set_forward_or_back_takes_what_a_planet_carries_along_and_leaves_it_where_it_stood() {
    let (mut world, walker) = world_with_a_walker();
    let planet = planet_on(
        &mut world,
        100,
        1.0e20,
        Some(orbit_about(Centre::Point([0.0; 3]), 1.0e6, 1.0e5)),
    );
    world.apply_rails(20);
    let near = voxels_from(&world, planet, [100.0, 3_000.0, -50.0]);
    let walker = walker_in_the_level(&mut world, &walker, near);
    let stands = |world: &ServerWorld| {
        position_of(world, planet)
            .displacement_to(world.entities().get(walker).unwrap().pose.position)
            .in_voxels()
    };
    let (stood, started_at) = (stands(&world), position_of(&world, planet));
    // Years ahead, then long before the world began.
    for date in [12_345_678, -5_000_000] {
        world.set_date(date);
        world.apply_rails(20);
        assert!(
            length(
                started_at
                    .displacement_to(position_of(&world, planet))
                    .in_voxels()
            ) > 1_000.0,
            "{date}: the planet is elsewhere"
        );
        assert!(
            difference(stands(&world), stood) < 1.0e-6,
            "{date}: {:?} against {stood:?}",
            stands(&world)
        );
    }
}

#[test]
fn a_ship_keeps_its_place_on_its_orbit_when_the_date_is_set_back_and_goes_on_round_when_it_is_set_forward()
 {
    let (mut world, _, planet) = a_star_and_a_planet();
    let distance = 9_000.0;
    let ship = a_ship_round(
        &mut world,
        planet,
        PLANET_MASS,
        [distance, 0.0, 0.0],
        [0.0, 0.0, circular_speed(PULL * PLANET_MASS, distance)],
    );
    for _ in 0..100 {
        pass_a_tick(&mut world);
    }
    let (round, planet_at) = (apart(&world, planet, ship), position_of(&world, planet));
    world.set_date(-1_000_000);
    world.apply_rails(20);
    assert_eq!(world.data().elapsed_time(), 100, "nothing went back");
    assert!(
        length(
            planet_at
                .displacement_to(position_of(&world, planet))
                .in_voxels()
        ) > 1_000.0
    );
    assert!(difference(apart(&world, planet, ship), round) < 1.0e-6);
    // Ten seconds on: the elapsed time goes on by them, and the ship round the planet.
    world.set_date(-999_800);
    world.apply_rails(20);
    assert_eq!(world.data().elapsed_time(), 300);
    assert!(difference(apart(&world, planet, ship), round) > 1_000.0);
}

#[test]
fn a_ship_that_leaves_a_sphere_after_the_date_was_set_back_starts_from_where_the_planet_is() {
    let (mut world, star, planet) = a_star_and_a_planet();
    let ship = a_ship_that_goes_out_of_the_sphere(&mut world, planet);
    // Half a year of the planet back: it is on the other side of the star from where the elapsed time would have it.
    let year = 2.0 * std::f64::consts::PI * PLANET_DISTANCE
        / circular_speed(PULL * STAR_MASS, PLANET_DISTANCE);
    world.set_date(-((year * 0.5 * 20.0) as i64));
    world.apply_rails(20);
    let orbit = orbit_of(&world, ship);
    let instant = orbit
        .leaves_at(the_sphere_of(&world, planet), orbit.since.unwrap())
        .unwrap()
        .expect("it leaves");
    let seconds = instant.units() as f64 / f64::from(instant.units_per_second());
    let tick_after = (seconds * 20.0).ceil() as u64;
    while world.data().elapsed_time() < tick_after {
        pass_a_tick(&mut world);
    }
    assert_eq!(world.rail_work().hand_overs, 1);
    assert_eq!(orbit_of(&world, ship).around, Centre::Grid(star));
    // It has only just left: it is at the sphere's edge from the planet, not across the system from it.
    let from_the_planet = length(apart(&world, planet, ship));
    let sphere = the_sphere_of(&world, planet);
    assert!(
        (from_the_planet / sphere - 1.0).abs() < 0.05,
        "{from_the_planet} from the planet, whose sphere is {sphere}"
    );
}

#[test]
fn a_level_whose_rails_were_put_is_put_again_when_it_is_asked_after_the_date_was_set() {
    let (mut world, _, planet) = a_star_and_a_planet();
    world.wake_level(LevelIndex::MAIN);
    assert!(world.level_is_placed(LevelIndex::MAIN));
    let before = position_of(&world, planet);
    // Back, so that the sky alone moves: the elapsed time is what it was.
    world.set_date(-1_000_000);
    assert!(!world.level_is_placed(LevelIndex::MAIN));
    assert!(!world.rails_of_a_level_are_placed(LevelIndex::MAIN));
    world.wake_level(LevelIndex::MAIN);
    assert!(world.level_is_placed(LevelIndex::MAIN));
    assert_ne!(position_of(&world, planet), before);
}

#[test]
fn a_free_ship_that_goes_on_a_rail_after_a_date_was_set_goes_on_from_where_it_is() {
    let run = |date: Option<i64>| {
        let (mut world, planet) = space();
        let ship = ship_at(
            &mut world,
            [10_000.0, 0.0, 0.0],
            [0.0, 0.0, circular_speed(PULL * 1.0e22, 10_000.0)],
        );
        if let Some(date) = date {
            world.set_date(date);
        }
        for _ in 0..200 {
            world.data.advance_clock(1);
            world.update_coasting(20);
            world.apply_rails(20);
        }
        assert!(rail_of(&world, ship).is_some(), "it coasts");
        apart(&world, planet, ship)
    };
    // (The planet of this world is held where it is, so the date changes nothing about where the ship ought to be.)
    let (after_a_date, without) = (run(Some(10_000_000)), run(None));
    assert!(
        difference(after_a_date, without) < 1.0e-3,
        "{after_a_date:?} against {without:?}"
    );
}

/// A planet that goes round a point and turns once in 1,000 seconds about an axis that is not one of the level's, and a walker, a free ship and a held one near it.
struct Turning {
    world: ServerWorld,
    planet: GridId,
    walker: EntityId,
    far: EntityId,
    ships: [GridId; 2],
}

fn a_turning_planet_with_things_near_it() -> Turning {
    let (mut world, walker) = world_with_a_walker();
    let mut rail = orbit_about(Centre::Point([0.0; 3]), 1.0e6, 1.0e5);
    rail.spin = Some(Spin::new([0.3, 1.0, -0.2], 1_000.0, 0.7).unwrap());
    let planet = planet_on(&mut world, 100, 1.0e20, Some(rail));
    world.apply_rails(20);
    let near = voxels_from(&world, planet, [100.0, 3_000.0, -50.0]);
    let far = voxels_from(&world, planet, [100.0, 30_000.0, -50.0]);
    let turned = Orientation::from_components([0.0, 0.6, 0.0, 0.8]).unwrap();
    let near_walker = walker_in_the_level(&mut world, &walker, near);
    world
        .set_entity_pose(near_walker, EntityPose::new(GridId::MAIN, near, turned))
        .unwrap();
    let far_walker = walker_in_the_level(&mut world, &walker, far);
    let ships = [[2_500.0, 40.0, 0.0], [-20.0, -40.0, 2_800.0]].map(|voxels| {
        let at = voxels_from(&world, planet, voxels);
        let ship = world
            .create_grid(LevelIndex::MAIN, GridPose::new(at, turned))
            .unwrap();
        world
            .set_grid_velocity(ship, [3.0, -2.0, 1.0], [0.1, 0.2, -0.3])
            .unwrap();
        ship
    });
    world.set_grid_held(ships[1], true).unwrap();
    // A tick, so that what is carried is what the planet has taken.
    pass_a_tick(&mut world);
    Turning {
        world,
        planet,
        walker: near_walker,
        far: far_walker,
        ships,
    }
}

impl Turning {
    /// Where a place of the world is in the planet's own coordinates.
    fn on_the_planet(&self, at: WorldPosition) -> [f64; 3] {
        let planet = self.world.data().grids().get(self.planet).unwrap();
        planet
            .pose
            .direction_to_local(planet.pose.position.displacement_to(at).in_voxels())
    }

    fn in_the_planet_axes(&self, direction: [f64; 3]) -> [f64; 3] {
        let planet = self.world.data().grids().get(self.planet).unwrap();
        planet.pose.direction_to_local(direction)
    }

    /// What should not change when the date jumps: of the walker, and of each ship, the place and the turn against the planet, and of each ship its speed against the planet
    /// and its turning.
    fn as_the_ground_sees_it(&self) -> Vec<[f64; 3]> {
        let planet = self.world.data().grids().get(self.planet).unwrap();
        let walker = self.world.entities().get(self.walker).unwrap().pose;
        let mut seen = vec![self.on_the_planet(walker.position)];
        let forward = |orientation: Orientation| {
            GridPose::new(
                WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]),
                orientation,
            )
            .direction_to_world([0.0, 0.0, 1.0])
        };
        seen.push(self.in_the_planet_axes(forward(walker.orientation)));
        for ship in self.ships {
            let ship = self.world.data().grids().get(ship).unwrap();
            seen.push(self.on_the_planet(ship.pose.position));
            seen.push(self.in_the_planet_axes(forward(ship.pose.orientation)));
            seen.push(self.in_the_planet_axes(
                [0, 1, 2].map(|axis| ship.linear_velocity[axis] - planet.linear_velocity[axis]),
            ));
            seen.push(self.in_the_planet_axes(ship.angular_velocity));
        }
        seen
    }
}

#[track_caller]
fn assert_the_same(now: &[[f64; 3]], then: &[[f64; 3]], what: &str) {
    assert_eq!(now.len(), then.len());
    for (index, (now, then)) in now.iter().zip(then).enumerate() {
        assert!(
            difference(*now, *then) < 1.0e-6,
            "{what}, part {index}: {now:?} against {then:?}"
        );
    }
}

#[test]
fn a_date_that_jumps_turns_what_is_near_a_planet_with_its_ground() {
    let mut turning = a_turning_planet_with_things_near_it();
    let seen = turning.as_the_ground_sees_it();
    let far = turning.world.entities().get(turning.far).unwrap().pose;
    let orientation_of = |turning: &Turning| {
        turning
            .world
            .data()
            .grids()
            .get(turning.planet)
            .unwrap()
            .pose
            .orientation
    };
    // A third of a turn on from the date, then long before the world began, then three times in one go without a tick.
    for dates in [vec![6_667], vec![-5_000_000], vec![123, -456, 7_890_123]] {
        let before = orientation_of(&turning);
        for date in &dates {
            turning.world.set_date(*date);
        }
        assert_ne!(orientation_of(&turning), before, "{dates:?}: it has turned");
        assert_the_same(&turning.as_the_ground_sees_it(), &seen, "at once");
        assert_eq!(turning.world.entities().get(turning.far).unwrap().pose, far);
    }
}

#[test]
fn a_tick_in_which_the_date_does_not_jump_carries_by_displacement_alone() {
    let mut turning = a_turning_planet_with_things_near_it();
    let of = |turning: &Turning| {
        let walker = turning.world.entities().get(turning.walker).unwrap().pose;
        let ship = turning.world.data().grids().get(turning.ships[0]).unwrap();
        (
            walker.orientation,
            ship.pose.orientation,
            ship.angular_velocity,
        )
    };
    let before = of(&turning);
    for _ in 0..20 {
        pass_a_tick(&mut turning.world);
    }
    assert_eq!(of(&turning), before);
}

#[test]
fn whoever_keeps_a_state_for_an_entity_is_told_once_how_a_jump_of_the_date_moved_it() {
    let mut turning = a_turning_planet_with_things_near_it();
    let pose = |turning: &Turning| turning.world.entities().get(turning.walker).unwrap().pose;
    let before = pose(&turning);
    let jumps = turning.world.date_jumps();
    assert_eq!(turning.world.take_date_jump(turning.walker), None);
    // Two jumps with nothing taken between them are told as one.
    turning.world.set_date(6_667);
    turning.world.set_date(-12_345);
    let after = pose(&turning);
    assert_eq!(turning.world.date_jumps(), jumps + 2);
    assert_eq!(turning.world.take_date_jump(turning.far), None);
    let jump = turning.world.take_date_jump(turning.walker).unwrap();
    assert!(
        difference(
            jump.displacement.in_voxels(),
            before.position.displacement_to(after.position).in_voxels()
        ) < 1.0e-6
    );
    let forward = |orientation: Orientation| {
        GridPose::new(
            WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]),
            orientation,
        )
        .direction_to_world([0.0, 0.0, 1.0])
    };
    assert!(
        difference(
            forward(jump.turn.compose(before.orientation)),
            forward(after.orientation)
        ) < 1.0e-9
    );
    assert_eq!(turning.world.take_date_jump(turning.walker), None);
    // A pose put on it after a jump is not moved by the jump.
    turning.world.set_date(6_667);
    turning
        .world
        .set_entity_pose(turning.walker, before)
        .unwrap();
    assert_eq!(turning.world.take_date_jump(turning.walker), None);
}

#[test]
fn a_date_that_jumps_in_the_middle_of_a_tick_moves_what_is_carried_once() {
    let mut turning = a_turning_planet_with_things_near_it();
    let seen = turning.as_the_ground_sees_it();
    turning.world.data.advance_clock(1);
    turning.world.apply_rails_before_the_step(20);
    turning.world.set_date(-5_000_000);
    turning.world.place_the_rails_that_waited();
    // The tick's own carry is by displacement alone, so the turn of one tick of the planet's spin is between them: 1/20000 of a turn, a voxel at 3,000 from the middle.
    for (now, then) in turning.as_the_ground_sees_it().iter().zip(&seen) {
        assert!(difference(*now, *then) < 2.0, "{now:?} against {then:?}");
    }
}
