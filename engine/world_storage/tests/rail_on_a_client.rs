//! Probe for step 4 of `docs/many-bodies-options.md` ("rails to the clients once"): can a client that is told only a body's rail, once, and the tick of the world, put
//! the body where the server has it, to the last bit, however far out it goes?
//!
//! The "client" here is a second world made of nothing but the rails as they go over a wire (`encode_rail`, `decode_rail`), the order of the ships (a body that goes round
//! another has the lower number) and the tick. It has never placed the bodies before and keeps nothing from an earlier tick. The "server" is a world that has placed
//! them at the tick before and keeps what it worked out (`RailMemo`), as the server does. Everything a client would call is in `world_storage`, which the client crate
//! already depends on, so this test uses nothing the client has not got.
//!
//! What it does not show: that the client's own code is written, that it has the tick and the rate of the ticks, or what the wire message is. It shows that the arithmetic
//! can be the same arithmetic.

use std::time::Instant;
use voxel_space::GridId;
use world_storage::WorldData;
use world_storage::rail::{
    Centre, Orbit, Rail, RailMemo, RailTime, Spin, decode_rail, encode_rail,
};
use world_storage::test_support::{ALL_PLUGINS, Game};

const TICKS_A_SECOND: u32 = 20;

/// Ticks from the start of a world to 1600 years in, and past it.
const TICKS: [u64; 9] = [
    0,
    1,
    20,
    12_345,
    1_000_000,
    1_000_000_000,
    1_000_000_000_000,
    1_000_000_000_000_000,
    1_000_000_000_000_000_000,
];

/// The rails of a small system, in the order of their bodies' numbers, and what each goes round (an index into the list, or nothing for a point of the level). Distances are
/// in voxels, which are metres: a planet, its moon, a far planet, a body at the distance of a star in a galaxy, and its moon.
fn system(ids: &[GridId]) -> Vec<(Rail, Option<usize>)> {
    let spin =
        |period: f64, angle: f64| Some(Spin::new([0.0, 1.0, 0.0], period, angle).expect("a spin"));
    let orbit = |around: Centre, radius: f64, ratio: f64, periapsis: f64, period: f64| {
        Some(
            Orbit::elliptical(
                around,
                [0.1, 1.0, -0.2],
                radius,
                ratio,
                periapsis,
                period,
                0.7,
            )
            .expect("an orbit"),
        )
    };
    let about = |index: usize| Centre::Grid(ids[index]);
    vec![
        // 0: a planet at 1.5e11 m, a little oval, turning once a day.
        (
            Rail {
                spin: spin(86_164.0, 0.3),
                orbit: orbit(Centre::Point([0.0; 3]), 1.5e11, 0.983, 1.8, 3.155_76e7),
            },
            None,
        ),
        // 1: its moon, at 3.84e8 m, round the planet's place.
        (
            Rail {
                spin: None,
                orbit: orbit(about(0), 3.84e8, 1.0, 0.0, 2.36e6),
            },
            Some(0),
        ),
        // 2: a far planet at 4.5e12 m.
        (
            Rail {
                spin: spin(57_996.0, 1.1),
                orbit: orbit(
                    Centre::Point([5.0e3, 0.0, -2.0e3]),
                    4.5e12,
                    0.99,
                    3.0,
                    5.2e9,
                ),
            },
            None,
        ),
        // 3: a body at 3e20 m (10 kiloparsecs) round the middle of a galaxy, once in 225 million years.
        (
            Rail {
                spin: None,
                orbit: orbit(Centre::Point([0.0; 3]), 3.0e20, 0.9, 0.4, 7.1e15),
            },
            None,
        ),
        // 4: a body that goes round that one at 1e13 m.
        (
            Rail {
                spin: spin(40_000.0, 0.0),
                orbit: orbit(about(3), 1.0e13, 0.5, 2.0, 1.0e9),
            },
            Some(3),
        ),
    ]
}

/// A world of `count` bodies with no rails, numbered in the order they are made, and their numbers.
fn bodies(game: &Game, count: usize) -> (WorldData, Vec<GridId>) {
    let mut world = game.new_world();
    let ids = (0..count)
        .map(|_| {
            let ship = game.sample_ship(&world, 0);
            world.grids_mut().create(ship)
        })
        .collect();
    (world, ids)
}

/// Puts these rails on the bodies, in order.
fn put_rails(world: &mut WorldData, ids: &[GridId], rails: &[(Rail, Option<usize>)]) {
    for (id, (rail, _)) in ids.iter().zip(rails) {
        world.grids_mut().get_mut(*id).expect("a body").rail = Some(rail.clone());
    }
}

/// A world with the rails of the system, as the server has it: every body made in order, so that a body is numbered above what it goes round.
fn world_with(game: &Game, rails: &[(Rail, Option<usize>)]) -> (WorldData, Vec<GridId>) {
    let (mut world, ids) = bodies(game, rails.len());
    put_rails(&mut world, &ids, rails);
    (world, ids)
}

/// What a client would be sent: each rail as bytes, with the number of the body it goes round (the numbers are those of the ships, so the rails that name a body say it by
/// number and are rebuilt by the same function).
fn over_the_wire(rails: &[(Rail, Option<usize>)]) -> Vec<(Vec<u8>, Option<usize>)> {
    rails
        .iter()
        .map(|(rail, around)| (encode_rail(rail), *around))
        .collect()
}

fn read_from_the_wire(sent: &[(Vec<u8>, Option<usize>)]) -> Vec<(Rail, Option<usize>)> {
    sent.iter()
        .map(|(bytes, around)| (decode_rail(bytes).expect("a rail"), *around))
        .collect()
}

fn state_of(world: &WorldData, ids: &[GridId]) -> Vec<String> {
    ids.iter()
        .map(|id| {
            let ship = world.grids().get(*id).expect("a ship");
            format!(
                "{:?} {:?} {:?} {:?}",
                ship.pose, ship.linear_velocity, ship.angular_velocity, ship.pose.orientation
            )
        })
        .collect()
}

#[test]
fn a_rail_sent_once_puts_a_body_where_the_server_has_it_at_every_time_from_nothing() {
    let game = Game::new(&ALL_PLUGINS);
    let (_, numbers) = bodies(&game, 5);
    let rails = system(&numbers);
    let (mut server, ids) = world_with(&game, &rails);
    let mut memory = RailMemo::default();
    // The bodies of the system are numbered in the order of the list, the same in every world made so, so the moon's `Centre::Grid` is right in the client's too.
    assert_eq!(ids, numbers);

    let sent = over_the_wire(&rails);
    let unplaced = state_of(&server, &ids);
    for tick in TICKS {
        // The server placed them a tick before, and again now.
        let before = RailTime::of_tick(tick.saturating_sub(1), TICKS_A_SECOND);
        let now = RailTime::of_tick(tick, TICKS_A_SECOND);
        let wrong_places = server.put_ships_on_their_rails_remembering(before, &mut memory);
        assert!(wrong_places.is_empty(), "tick {tick}: {wrong_places:?}");
        let wrong_places = server.put_ships_on_their_rails_remembering(now, &mut memory);
        assert!(wrong_places.is_empty(), "tick {tick}: {wrong_places:?}");

        // A client that has just joined: new bodies from the rails it was told, one placing, no memory.
        let (mut client, client_ids) = world_with(&game, &read_from_the_wire(&sent));
        assert_eq!(client_ids, ids);
        let wrong_places = client.put_ships_on_their_rails(now);
        assert!(wrong_places.is_empty());

        // (The comparison is no proof if nothing was placed: every body has left where it was made.)
        for (made, placed) in unplaced.iter().zip(state_of(&client, &client_ids)) {
            assert_ne!(*made, placed, "tick {tick}: a body was not placed");
        }
        assert_eq!(
            state_of(&client, &client_ids),
            state_of(&server, &ids),
            "tick {tick}: the client and the server put a body in different places"
        );
    }
}

#[test]
fn a_rail_changed_in_its_last_bit_is_seen_at_a_great_distance() {
    // The check above means something only if it can tell: a period that is one ulp off puts the far body somewhere else by the time a thousand years have gone.
    let game = Game::new(&ALL_PLUGINS);
    let (_, numbers) = bodies(&game, 5);
    let rails = system(&numbers);
    let mut changed = rails.clone();
    let (rail, around) = &changed[2];
    let orbit = rail.orbit.as_ref().unwrap();
    let mut elements = orbit.elements.clone();
    let period = elements.period.to_f64();
    elements.period = wide_float::WideFloat::from_f64(
        f64::from_bits(period.to_bits() + 1),
        elements.period.precision(),
    )
    .unwrap();
    changed[2] = (
        Rail {
            spin: rail.spin,
            orbit: Some(Orbit::from_elements(orbit.around, elements).unwrap()),
        },
        *around,
    );
    let (mut first, ids) = world_with(&game, &rails);
    let (mut second, _) = world_with(&game, &changed);
    let time = RailTime::of_tick(1_000_000_000_000, TICKS_A_SECOND);
    first.put_ships_on_their_rails(time);
    second.put_ships_on_their_rails(time);
    assert_ne!(
        state_of(&first, &ids)[2],
        state_of(&second, &ids)[2],
        "the check cannot tell a rail that is one bit off"
    );
}

#[test]
fn what_a_rail_costs_a_client_to_place_is_measured() {
    // Not a bound: this prints what one placing of the five bodies costs when nothing is remembered, as a client that has just joined would pay, and when it is.
    let game = Game::new(&ALL_PLUGINS);
    let (_, numbers) = bodies(&game, 5);
    let rails = system(&numbers);
    let (mut world, _) = world_with(&game, &rails);
    let sizes: Vec<usize> = rails
        .iter()
        .map(|(rail, _)| encode_rail(rail).len())
        .collect();
    println!("a rail as it goes over a wire, in bytes: {sizes:?}");
    let rounds = 200u64;
    let started = Instant::now();
    for round in 0..rounds {
        world.put_ships_on_their_rails(RailTime::of_tick(1_000_000 + round, TICKS_A_SECOND));
    }
    let cold = started.elapsed().as_secs_f64() / rounds as f64 / rails.len() as f64;
    let mut memory = RailMemo::default();
    let started = Instant::now();
    for round in 0..rounds {
        world.put_ships_on_their_rails_remembering(
            RailTime::of_tick(2_000_000 + round, TICKS_A_SECOND),
            &mut memory,
        );
    }
    let remembering = started.elapsed().as_secs_f64() / rounds as f64 / rails.len() as f64;
    println!(
        "a body placed from its rail: {:.1} microseconds with nothing remembered, {:.1} remembering what an orbit needs whatever the time",
        cold * 1e6,
        remembering * 1e6
    );
}
