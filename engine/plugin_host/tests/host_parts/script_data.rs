//! What scripts read of the game: what plugins declare, what the engine shows of ships, planets and levels, and who may read
//! it (`scripting-data-review.md` D2 to D5, and the owner's positions of 2026-12-02).

use plugin_host::{Datum, ScriptAttribute, Seen, Subject, Thing, grid_number};
use voxel_space::{BrickBox, GridPose, LevelIndex};
use world_storage::GridTerrain;
use world_storage::rail::{Rail, Spin};

use super::*;

const SECRET: &str = "engine:script.observe_other_players";

/// A kind of body for putting a player aboard something, since this game has no players' entities of its own.
fn body_kind() -> EntityKindSpec {
    EntityKindSpec::new("test:body")
}

/// Declares a player's `mood` (their own business) and `colour` (anyone's), and makes ships and planets.
///
/// `/make ship|planet X` makes one at (X, 100, 0) in the main level, weighing 500 kg, going 1 voxel a second along x and
/// turning; `/park N` puts one in a file; `/remove N` removes one; `/board N` puts the caller's body aboard ship N; `/rail N`
/// puts a planet on a rail that only turns it, a quarter turn round the upright from the start and then hardly at all.
pub(super) fn plugin_with_things() -> Box<dyn Plugin> {
    plugin("test:things", |registrar| {
        registrar.entity_kind(body_kind());
        registrar.script_attribute(
            ScriptAttribute::new(Subject::Player, "mood", "how they feel"),
            |_, thing| match thing {
                Thing::Player(_) => Ok(Datum::Text("calm".to_owned())),
                _ => Err("not a player".to_owned()),
            },
        );
        registrar.script_attribute(
            ScriptAttribute::new(Subject::Player, "colour", "their colour").seen_by_anyone(),
            |_, _| Ok(Datum::Text("green".to_owned())),
        );
        registrar.script_attribute(
            ScriptAttribute::new(Subject::Player, "broken", "never readable"),
            |_, _| Err("this cannot be read today".to_owned()),
        );
        let command = |name| CommandSpec::new(name, "makes things").class(CommandClass::Change);
        registrar.command(
            command("make")
                .argument(Argument::choice("what", &["ship", "planet"]))
                .argument(Argument::integer("x")),
            |context, client, arguments| {
                let x = i128::from(arguments.integer(1));
                let pose = GridPose {
                    position: WorldPosition::from_voxels([x as f64, 100.0, 0.0]),
                    orientation: Orientation::IDENTITY,
                };
                let world = context.world();
                let grid = world.create_grid(LevelIndex::MAIN, pose).unwrap();
                world.set_grid_mass(grid, 500.0, [0.5, 0.5, 0.5]).unwrap();
                world
                    .set_grid_velocity(grid, [1.0, 0.0, 0.0], [0.0, 0.5, 0.0])
                    .unwrap();
                if arguments.word(0) == "planet" {
                    let generator = world.data().main().terrain.default_generator();
                    let brick = BrickCoordinate::new(0, 0, 0);
                    world
                        .set_grid_terrain(
                            grid,
                            GridTerrain {
                                generator,
                                // (a planet carries out to one and a half times the farthest brick its terrain makes)
                                extent: BrickBox::around(brick, 4),
                                mass: 9000.0,
                                atmosphere_radius: 0.0,
                            },
                        )
                        .unwrap();
                }
                context.reply(client, &format!("made {}", grid_number(grid)));
            },
        );
        registrar.command(
            command("rail").argument(Argument::integer("number")),
            |context, client, arguments| {
                let turned = Rail {
                    spin: Some(Spin {
                        axis: [0.0, 1.0, 0.0],
                        period: 1.0e12,
                        angle: std::f64::consts::FRAC_PI_2,
                        precession: None,
                    }),
                    orbit: None,
                };
                context
                    .world()
                    .set_grid_rail(grid_of_number(arguments.integer(0)), Some(turned))
                    .unwrap();
                context.reply(client, "on a rail");
            },
        );
        registrar.command(
            command("park").argument(Argument::integer("number")),
            |context, client, arguments| {
                let grid = grid_of_number(arguments.integer(0));
                context.world().park_ship(grid, false).unwrap();
                context.reply(client, "parked");
            },
        );
        registrar.command(
            command("remove").argument(Argument::integer("number")),
            |context, client, arguments| {
                context
                    .world()
                    .remove_grid(grid_of_number(arguments.integer(0)));
                context.reply(client, "removed");
            },
        );
        registrar.command(
            CommandSpec::new("show", "says its words")
                .class(CommandClass::Read)
                .argument(Argument::rest("words").optional()),
            |context, client, arguments| context.reply(client, &arguments.rest(0).join("|")),
        );
        registrar.command(
            command("board").argument(Argument::integer("number")),
            |context, client, arguments| {
                let grid = grid_of_number(arguments.integer(0));
                let pose = EntityPose::new(
                    grid,
                    WorldPosition::from_voxels([0.5, 1.5, 0.5]),
                    Orientation::IDENTITY,
                );
                let world = context.world();
                let body = world
                    .spawn_entity(&id("test:body"), pose, ComponentBag::new())
                    .unwrap();
                world.set_client_focus(client, Some(body));
                context.reply(client, "aboard");
            },
        );
    })
}

pub(super) fn grid_of_number(number: i64) -> GridId {
    GridId::new(GridId::FIRST_ALLOCATED + u64::try_from(number).unwrap())
}

/// Root (`player`) and `player_2`, who has been allowed to run code but not to observe other players.
pub(super) fn reading() -> (Rig, Client, Client) {
    let game = game();
    let world = sample_world(&game);
    let host = PluginHost::new(vec![plugin_with_things()], &world)
        .unwrap()
        .with_roots(Roots::of([key_of(1)]));
    let (listener, connector) = loopback_listener();
    let layout = world.main().overrides.layout().clone();
    let block = layout.channel_index(&id("core:block")).unwrap();
    let malformed = host.malformed_messages_counter();
    let server = Server::new(
        ServerConfig::new(id("test_game:game")),
        world,
        &game.registries(),
        Box::new(host),
        Box::new(listener),
    )
    .unwrap();
    let mut rig = Rig {
        server,
        connector,
        block,
        malformed,
        declared: Vec::new(),
        checked: Ok(()),
        joined: 0,
    };
    let mut root = rig.join();
    let mut second = rig.join();
    rig.server.step();
    say(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = (root.replies(), second.replies());
    (rig, root, second)
}

pub(super) fn run(rig: &mut Rig, client: &mut Client, line: &str) -> Vec<String> {
    say(rig, client, line)
}

/// The one line a script line says.
pub(super) fn one(rig: &mut Rig, client: &mut Client, line: &str) -> String {
    let said = run(rig, client, line);
    assert_eq!(said.len(), 1, "{line}: {said:?}");
    said.into_iter().next().unwrap()
}

const OTHER: &str = ">other = server.players.get_by_nickname('player')";

pub(super) fn refused(what: &str) -> String {
    format!("PermissionError: you may not read {what}: it is for ops ({SECRET})")
}

// === what plugins declare ===

#[test]
fn the_players_that_are_no_one_are_in_no_place_and_say_so_of_what_a_player_has() {
    let (mut rig, _root, _second) = reading();
    let mut console = |code: &str| rig.server.run_console_command(code);
    for (who, noun) in [
        ("CONSOLE_PLAYER", "the console"),
        ("OWNERLESS_BLOCK_PLAYER", "a block with no owner"),
    ] {
        // what a plugin declared of players, and nothing it did not
        for attribute in ["mood", "colour", "broken"] {
            assert_eq!(
                console(&format!(">{who}.{attribute}")),
                [format!("LookupError: {noun} is not in the world")],
                "{who}.{attribute}"
            );
        }
        assert_eq!(
            console(&format!(">{who}.weight")),
            ["AttributeError: 'Player' object has no attribute 'weight'"],
            "{who}.weight"
        );
    }
}

#[test]
fn a_plugin_declares_what_a_script_reads_and_who_may() {
    let (mut rig, mut root, mut second) = reading();
    assert_eq!(
        one(&mut rig, &mut second, ">get_calling_player().mood"),
        "'calm'"
    );
    run(&mut rig, &mut second, OTHER);
    assert_eq!(one(&mut rig, &mut second, ">other.colour"), "'green'");
    assert_eq!(one(&mut rig, &mut second, ">other.nickname"), "'player'");
    assert_eq!(
        one(&mut rig, &mut second, ">other.mood"),
        refused("the mood of another player")
    );
    // root may observe anyone
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.players.get_by_nickname('player_2').mood"
        ),
        "'calm'"
    );
}

#[test]
fn the_permission_to_observe_is_granted_like_any_other_and_a_refusal_is_remembered() {
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut second, OTHER);
    run(&mut rig, &mut second, ">other.mood");
    let why = run(&mut rig, &mut root, "/perm why player_2");
    assert!(
        why.iter()
            .any(|line| line.contains("observe_other_players")),
        "{why:?}"
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            &format!("/perm grant everyone {SECRET}")
        ),
        [format!("everyone is now allowed {SECRET}")]
    );
    assert_eq!(one(&mut rig, &mut second, ">other.mood"), "'calm'");
}

#[test]
fn a_script_can_catch_a_read_it_may_not_make() {
    let (mut rig, _root, mut second) = reading();
    run(&mut rig, &mut second, OTHER);
    assert_eq!(
        run(
            &mut rig,
            &mut second,
            ">try:\n    other.mood\nexcept PermissionError:\n    print('not mine')"
        ),
        ["not mine"]
    );
}

/// Where the interpreter is part way through its own work and cannot pause, it asks the server on the spot.
#[test]
fn a_sort_key_or_the_function_given_to_map_reads_the_game_with_the_same_permissions() {
    let (mut rig, mut root, mut second) = reading();
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">[p.nickname for p in sorted(server.players.get_all(), key=lambda p: p.nickname, reverse=True)]"
        ),
        "['player_2', 'player']"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">list(map(lambda p: p.mood, server.players.get_all()))"
        ),
        "['calm', 'calm']"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">list(map(lambda p: p.mood, server.players.get_all()))"
        ),
        refused("the mood of another player")
    );
    let why = run(&mut rig, &mut root, "/perm why player_2");
    assert!(
        why.iter()
            .any(|line| line.contains("observe_other_players")),
        "{why:?}"
    );
    // and a command runs from there as from anywhere, its reply first
    let said = run(
        &mut rig,
        &mut root,
        ">list(map(lambda n: commands.help().ok, [1]))",
    );
    assert!(said.len() > 1, "{said:?}");
    assert_eq!(said.last().map(String::as_str), Some("[True]"));
}

#[test]
fn what_cannot_be_read_now_says_why_and_what_nobody_declared_is_no_attribute() {
    let (mut rig, _root, mut second) = reading();
    assert_eq!(
        one(&mut rig, &mut second, ">get_calling_player().broken"),
        "LookupError: this cannot be read today"
    );
    let said = one(&mut rig, &mut second, ">get_calling_player().weight");
    assert!(said.starts_with("AttributeError"), "{said}");
}

#[test]
fn two_declarations_of_one_name_stop_the_host_and_so_does_a_name_python_cannot_use() {
    let declaring = |plugin_name: &'static str, subject, name: &'static str| {
        plugin(plugin_name, move |registrar| {
            registrar.script_attribute(ScriptAttribute::new(subject, name, "x"), |_, _| {
                Ok(Datum::None)
            });
        })
    };
    assert_eq!(
        registration_error(vec![
            declaring("test:a", Subject::Ship, "colour"),
            declaring("test:b", Subject::Ship, "colour"),
        ]),
        Some(RegistrationError::DuplicateScriptAttribute {
            subject: "ship",
            name: "colour".to_owned()
        })
    );
    // the engine's own names are taken too
    assert_eq!(
        registration_error(vec![declaring("test:a", Subject::Ship, "mass")]),
        Some(RegistrationError::DuplicateScriptAttribute {
            subject: "ship",
            name: "mass".to_owned()
        })
    );
    // the same name on another kind of thing is another attribute
    assert_eq!(
        registration_error(vec![declaring("test:a", Subject::Level, "mass")]),
        None
    );
    for name in ["_hidden", "Mass", "two words", "9lives", ""] {
        assert_eq!(
            registration_error(vec![declaring("test:a", Subject::Level, name)]),
            Some(RegistrationError::BadScriptAttributeName(name.to_owned())),
            "{name:?}"
        );
    }
}

#[test]
fn the_host_lists_what_scripts_can_read() {
    let host = PluginHost::new(vec![plugin_with_things()], &sample_world(&game())).unwrap();
    let attributes = host.script_attributes();
    let found = |subject, name: &str| {
        attributes
            .iter()
            .find(|attribute| attribute.subject() == subject && attribute.name() == name)
            .unwrap_or_else(|| panic!("{subject:?}.{name}"))
    };
    assert_eq!(
        found(Subject::Player, "mood").seen(),
        Seen::ByThoseItConcerns
    );
    assert_eq!(found(Subject::Player, "colour").seen(), Seen::ByAnyone);
    assert_eq!(found(Subject::Ship, "mass").seen(), Seen::ByThoseItConcerns);
    assert_eq!(
        found(Subject::Planet, "position_in_level").seen(),
        Seen::ByAnyone
    );
    assert!(
        attributes
            .iter()
            .all(|attribute| !attribute.summary().is_empty())
    );
}

// === levels ===

#[test]
fn levels_are_found_by_name_whole_or_by_the_part_after_the_colon() {
    let (mut rig, mut root, _second) = reading();
    let name = one(&mut rig, &mut root, ">server.levels.get_all()[0].name");
    let whole = name.trim_matches('\'').to_owned();
    let short = whole.split_once(':').unwrap().1.to_owned();
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &format!(">server.levels.get_by_name('{short}').name")
        ),
        name
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &format!(">server.levels.get_by_name('{whole}') == server.levels.get_all()[0]")
        ),
        "True"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">server.levels.get_by_name('nowhere')"),
        "LookupError: no level is called 'nowhere'"
    );
}

// === ships ===

#[test]
fn ships_are_listed_and_read() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, "/make ship 20");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">[ship.number for ship in server.ships.get_all()]"
        ),
        "[0, 1]"
    );
    run(&mut rig, &mut root, ">ship = server.ships.get_by_number(1)");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">(ship.mass, ship.held, ship.vanishes, ship.loaded)"
        ),
        "(500.0, False, False, True)"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">(ship.velocity_in_level.x, ship.spin.y)"
        ),
        "(1.0, 0.5)"
    );
    // the middle of its mass, which has moved a little at a voxel a second
    assert_eq!(
        one(&mut rig, &mut root, ">20.4 < ship.position_in_level.x < 22"),
        "True"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">ship.voxel_in_level[1:]"),
        "(100, 0)"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">ship.level == server.levels.get_all()[0]"
        ),
        "True"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">(ship.planet, ship.position_in_planet, ship.players, ship.coupled)"
        ),
        "(None, None, [], [])"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">server.ships.get_by_number(7)"),
        "LookupError: there is no ship 7"
    );
}

#[test]
fn a_position_is_three_numbers_with_no_arithmetic() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(
        &mut rig,
        &mut root,
        ">ship = server.ships.get_by_number(0)\np = ship.velocity_in_level",
    );
    assert_eq!(
        one(&mut rig, &mut root, ">p"),
        "Velocity(x=1.0, y=0.0, z=0.0)"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">p == ship.velocity_in_level"),
        "True"
    );
    assert_eq!(one(&mut rig, &mut root, ">p == ship.spin"), "False");
    for line in [">p + p", ">p * 2", ">x, y, z = p", ">p[0]"] {
        let said = one(&mut rig, &mut root, line);
        assert!(said.starts_with("TypeError"), "{line}: {said}");
    }
}

#[test]
fn another_ship_is_read_only_by_who_may_observe_but_everyone_may_count_them() {
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">[ship.number for ship in server.ships.get_all()]"
        ),
        "[0]"
    );
    for name in ["mass", "position_in_level", "level", "players", "loaded"] {
        assert_eq!(
            one(
                &mut rig,
                &mut second,
                &format!(">server.ships.get_by_number(0).{name}")
            ),
            refused(&format!("the {name} of a ship you are not aboard")),
            "{name}"
        );
    }
    // nor is it among the ships of a level, for one who may not look
    assert_eq!(
        one(&mut rig, &mut second, ">server.levels.get_all()[0].ships"),
        "[]"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">len(server.levels.get_all()[0].ships)"
        ),
        "1"
    );
}

#[test]
fn the_ship_one_is_aboard_is_ones_own_business() {
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, "/make ship 20");
    assert_eq!(
        run(&mut rig, &mut root, "/perm grant everyone board"),
        ["everyone is now allowed test:board"]
    );
    let _ = second.replies();
    assert_eq!(run(&mut rig, &mut second, "/board 1"), ["aboard"]);
    assert_eq!(
        one(&mut rig, &mut second, ">server.ships.get_by_number(1).mass"),
        "500.0"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">server.ships.get_by_number(1).players == [get_calling_player()]"
        ),
        "True"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">[ship.number for ship in server.levels.get_all()[0].ships]"
        ),
        "[1]"
    );
    assert_eq!(
        one(&mut rig, &mut second, ">server.ships.get_by_number(0).mass"),
        refused("the mass of a ship you are not aboard")
    );
}

#[test]
fn a_ship_in_a_file_has_its_number_level_and_position_and_is_not_brought_out_by_reading() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, ">ship = server.ships.get_by_number(0)");
    assert_eq!(run(&mut rig, &mut root, "/park 0"), ["parked"]);
    assert_eq!(
        one(&mut rig, &mut root, ">(ship.number, ship.loaded)"),
        "(0, False)"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">ship.voxel_in_level[1:]"),
        "(100, 0)"
    );
    for name in ["mass", "velocity_in_level", "held"] {
        assert_eq!(
            one(&mut rig, &mut root, &format!(">ship.{name}")),
            "LookupError: that ship is put away in a file: only its number, level and position can be read",
            "{name}"
        );
    }
    assert_eq!(one(&mut rig, &mut root, ">ship.loaded"), "False");
    assert!(
        rig.server.world().grids().get(grid_of_number(0)).is_none(),
        "reading brought it back"
    );
}

#[test]
fn a_ship_that_is_gone_is_an_error_to_read_but_still_says_which_it_was() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, ">ship = server.ships.get_by_number(0)");
    run(&mut rig, &mut root, "/remove 0");
    assert_eq!(
        one(&mut rig, &mut root, ">ship.mass"),
        "LookupError: that ship is not there any more"
    );
    assert_eq!(one(&mut rig, &mut root, ">ship.number"), "0");
    assert_eq!(one(&mut rig, &mut root, ">ship"), "Ship(number=0)");
}

// === planets ===

#[test]
fn a_planet_is_no_ship_and_anyone_may_read_it() {
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut root, "/make planet 400");
    run(&mut rig, &mut root, "/make ship 10");
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">[planet.number for planet in server.planets.get_all()]"
        ),
        "[0]"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">[ship.number for ship in server.ships.get_all()]"
        ),
        "[1]"
    );
    run(
        &mut rig,
        &mut second,
        ">planet = server.planets.get_by_number(0)",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">399 < planet.position_in_level.x < 404"
        ),
        "True"
    );
    assert_eq!(
        one(&mut rig, &mut second, ">planet.level.planets == [planet]"),
        "True"
    );
    let name = one(&mut rig, &mut second, ">planet.name");
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            &format!(">server.planets.get_by_name({name}) == planet")
        ),
        "True"
    );
    assert_eq!(
        one(&mut rig, &mut second, ">server.ships.get_by_number(0)"),
        "LookupError: there is no ship 0"
    );
    // two of one generator have one name between them
    run(&mut rig, &mut root, "/make planet 800");
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            &format!(">server.planets.get_by_name({name})")
        ),
        format!("ValueError: 2 planets are called {name}")
    );
}

#[test]
fn what_stands_on_a_planet_is_on_that_planet() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make planet 400");
    assert_eq!(run(&mut rig, &mut root, "/board 0"), ["aboard"]);
    // a planet one stands on is no ship one is aboard: its own business is not thereby one's own
    assert_eq!(one(&mut rig, &mut root, ">server.ships.get_all()"), "[]");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.planets.get_by_number(0).number"
        ),
        "0"
    );
}

#[test]
fn a_planet_lists_the_ships_near_it_as_a_ship_names_its_planet() {
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut root, "/make planet 400");
    run(&mut rig, &mut root, "/make ship 410");
    run(&mut rig, &mut root, "/make ship 900");
    run(
        &mut rig,
        &mut root,
        ">planet = server.planets.get_by_number(0)",
    );
    // the near ship is the planet's, the far one is nobody's
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">planet.ships == [server.ships.get_by_number(1)]"
        ),
        "True"
    );
    // each way is the other's: a ship names the planet that lists it, a planet lists the ships that name it
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">all(ship in ship.planet.ships for ship in server.ships.get_all() if ship.planet)"
        ),
        "True"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">all(ship.planet == planet for planet in server.planets.get_all() for ship in planet.ships)"
        ),
        "True"
    );
    // a ship is another's business, as a level's list of them says: one who may not observe others sees only their own
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">server.planets.get_by_number(0).ships"
        ),
        "[]"
    );
    assert_eq!(
        one(&mut rig, &mut second, ">len(server.planets.get_all())"),
        "1"
    );
}

#[test]
fn what_is_near_a_planet_has_its_place_in_the_planets_own_coordinates_which_turn_with_it() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make planet 400");
    run(&mut rig, &mut root, "/make ship 410");
    run(&mut rig, &mut root, "/make ship 900");
    // near a planet counts whether or not it is on a rail (the owner, 2026-12-02)
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.ships.get_by_number(1).planet == server.planets.get_by_number(0)"
        ),
        "True"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.ships.get_by_number(2).planet is None"
        ),
        "True"
    );
    // not turned yet: along x from the planet, as in the level
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">p = server.ships.get_by_number(1).position_in_planet
(8 < abs(p.x) < 13, abs(p.z) < 2)"
        ),
        "(True, True)"
    );
    assert_eq!(run(&mut rig, &mut root, "/rail 0"), ["on a rail"]);
    rig.server.step();
    run(&mut rig, &mut root, ">ship = server.ships.get_by_number(1)");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">ship.planet == server.planets.get_by_number(0)"
        ),
        "True"
    );
    // the ship is about ten voxels along x from the planet, and the planet is turned a quarter round: along its z
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">p = ship.position_in_planet
(abs(p.x) < 2, 0 < p.y < 1, 8 < abs(p.z) < 13)"
        ),
        "(True, True, True)"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.ships.get_by_number(2).planet is None"
        ),
        "True"
    );
}

#[test]
fn a_level_shows_who_is_in_it_only_to_who_may_observe_but_everyone_sees_themselves() {
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, "/perm grant everyone board");
    let _ = second.replies();
    run(&mut rig, &mut root, "/board 0");
    run(&mut rig, &mut second, "/board 0");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">[p.nickname for p in server.levels.get_all()[0].players]"
        ),
        "['player', 'player_2']"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">[p.nickname for p in server.levels.get_all()[0].players]"
        ),
        "['player_2']"
    );
    // those aboard their own ship they see, being aboard it
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">[p.nickname for p in server.ships.get_by_number(0).players]"
        ),
        "['player', 'player_2']"
    );
}

#[test]
fn the_voxel_of_a_place_below_zero_is_the_one_below() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship -10");
    // its middle is half a voxel and a little drift above -10
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.ships.get_by_number(0).voxel_in_level[0]"
        ),
        "-10"
    );
}

#[test]
fn a_ship_near_a_planet_has_a_speed_against_it_which_takes_the_planets_turning_into_account() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make planet 400");
    run(&mut rig, &mut root, "/make ship 410");
    run(&mut rig, &mut root, "/make ship 900");
    // both go a voxel a second along x; the planet also turns half a radian a second round the upright, and the ship is some
    // ten and a half voxels along x from it, so against the turning planet the ship goes about 5.25 voxels a second
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">import math\nv = server.ships.get_by_number(1).velocity_in_planet\n4.5 < math.sqrt(v.x * v.x + v.z * v.z) < 6.0"
        ),
        "True"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.ships.get_by_number(2).velocity_in_planet is None"
        ),
        "True"
    );
}

#[test]
fn the_server_has_attributes_a_plugin_declares_but_its_collections_are_its_own() {
    let declaring = |name: &'static str| {
        plugin("test:s", move |registrar| {
            registrar.script_attribute(
                ScriptAttribute::new(Subject::Server, name, "x").seen_by_anyone(),
                |_, _| Ok(Datum::Integer(7)),
            );
        })
    };
    for name in ["players", "ships", "planets", "levels", "ticks"] {
        assert_eq!(
            registration_error(vec![declaring(name)]),
            Some(RegistrationError::DuplicateScriptAttribute {
                subject: "server",
                name: name.to_owned()
            }),
            "{name}"
        );
    }
    assert_eq!(registration_error(vec![declaring("weather")]), None);
}

// === what a handle is to a command ===

#[test]
fn a_handle_given_to_a_command_is_what_the_command_calls_that_thing() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, "/make planet 20");
    let level = one(&mut rig, &mut root, ">server.levels.get_all()[0].name");
    let level = level.trim_matches('\'').to_owned();
    // a player by key, a ship and a planet by number, a level by name
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">r = commands.show(server.players.get_by_nickname('player_2'), server.ships.get_by_number(0), server.planets.get_by_number(1), server.levels.get_all()[0])"
        ),
        [format!("{}|0|1|{level}", key_of(2))]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">r = commands.show(words=[get_calling_player(), server.ships.get_by_number(0)])"
        ),
        [format!("{}|0", key_of(1))]
    );
}

#[test]
fn a_command_that_takes_a_ship_by_number_takes_the_ship() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">r = commands.board(server.ships.get_by_number(0))"
        ),
        ["aboard"]
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.ships.get_by_number(0).players == [get_calling_player()]"
        ),
        "True"
    );
}

#[test]
fn a_thing_that_is_gone_is_said_so_where_a_command_would_have_been_given_it() {
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    quietly_one(&mut rig, &mut root, ">ship = server.ships.get_by_number(0)");
    quietly_one(
        &mut rig,
        &mut root,
        ">friend = server.players.get_by_nickname('player_2')",
    );
    run(&mut rig, &mut root, "/remove 0");
    assert_eq!(
        one(&mut rig, &mut root, ">commands.show(ship)"),
        "LookupError: that ship is not there any more"
    );
    // a player who is away is still who they were: the key is what a command wants of them
    second.send(&ClientMessage::Goodbye);
    rig.server.step();
    assert_eq!(
        one(&mut rig, &mut root, ">r = commands.show(friend)"),
        key_of(2).to_string()
    );
}

#[test]
fn the_players_that_are_no_one_are_no_one_a_command_can_name() {
    let (mut rig, _root, _second) = reading();
    for who in ["CONSOLE_PLAYER", "OWNERLESS_BLOCK_PLAYER"] {
        let said = rig
            .server
            .run_console_command(&format!(">commands.show({who})"));
        assert_eq!(
            said,
            ["TypeError: a command cannot name the console or a block with no owner as a player"],
            "{who}"
        );
    }
}

#[test]
fn what_is_no_thing_of_the_game_is_still_no_argument() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">commands.show(server.ships.get_by_number(0).position_in_level)"
        ),
        "TypeError: a command takes numbers, truths, texts, lists of these, and players, ships, planets and levels"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">commands.show({'a': 1})"),
        "TypeError: a value of type 'dict' cannot be given to the game"
    );
}

fn quietly_one(rig: &mut Rig, client: &mut Client, line: &str) {
    assert_eq!(run(rig, client, line), Vec::<String>::new(), "{line}");
}
