//! What the plugin host does, checked through a real server and the pretend game of
//! `world_storage::test_support`.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use entities::{ComponentBag, EntityKindSpec, ItemSpec};
use namespaced_id::NamespacedId;
use plugin_host::{
    Argument, CASCADE_LIMIT, CommandClass, CommandSpec, CommandValue, DefaultAccess,
    EntityDespawned, EntitySpawned, Event, HandlerSpec, ListKeeper, Ops, Phase, PlayerJoined,
    PlayerLeft, Plugin, PluginHost, Registrar, RegistrationError, Roots, SETUP_CODE_WAIT_TICKS,
    SaveScope, ShipParked, SystemSpec, Verdict,
};
use protocol::{ClientMessage, EntityId, Message, PlayerKey, ServerMessage};
use server::test_support::{log_in, test_identity};
use server::{GameLogic, GridView, Server, ServerConfig};
use transport::Connection;
use transport::loopback::{LoopbackConnection, loopback_listener};
use voxel_grid::ChannelIndex;
use voxel_space::{
    BrickCoordinate, EntityPose, GridId, Orientation, VoxelCoordinate, WorldPosition,
};
use world_storage::Section;
use world_storage::test_support::{Game, Plugin as FixturePlugin, id, sample_world};

/// A message kind whose payload is any bytes at all.
macro_rules! bytes_message {
    ($name:ident, $kind:expr) => {
        #[derive(Debug, PartialEq)]
        struct $name(Vec<u8>);

        impl Message for $name {
            fn kind() -> NamespacedId {
                id($kind)
            }
            fn encode(&self) -> Vec<u8> {
                self.0.clone()
            }
            fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
                Ok(Self(payload.to_vec()))
            }
            fn samples() -> Vec<Self> {
                vec![Self(vec![1, 2, 3])]
            }
        }
    };
}

bytes_message!(Kind, "test:kind");
bytes_message!(Hello, "test:hello");
bytes_message!(Walk, "test:walk");

/// A message that is exactly one number.
#[derive(Debug, PartialEq)]
struct Number(u32);

impl Message for Number {
    fn kind() -> NamespacedId {
        id("test:number")
    }
    fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        writer.write_u32(self.0);
        writer.into_bytes()
    }
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let number = reader.read_u32()?;
        reader.finish()?;
        Ok(Self(number))
    }
    fn samples() -> Vec<Self> {
        vec![Self(0), Self(u32::MAX)]
    }
}

/// A message that is exactly one yes or no.
#[derive(Debug, PartialEq)]
struct Flag(bool);

impl Message for Flag {
    fn kind() -> NamespacedId {
        id("test:flag")
    }
    fn encode(&self) -> Vec<u8> {
        vec![u8::from(self.0)]
    }
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        match payload {
            [0] => Ok(Self(false)),
            [1] => Ok(Self(true)),
            _ => Err(DecodeError::Invalid("not a flag")),
        }
    }
    fn samples() -> Vec<Self> {
        vec![Self(false), Self(true)]
    }
}

/// A message whose decoder takes whatever follows the number.
#[derive(Debug, PartialEq)]
struct Sloppy(u32);

impl Message for Sloppy {
    fn kind() -> NamespacedId {
        id("test:sloppy")
    }
    fn encode(&self) -> Vec<u8> {
        self.0.to_le_bytes().to_vec()
    }
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        Ok(Self(ByteReader::new(payload).read_u32()?))
    }
    fn samples() -> Vec<Self> {
        vec![Self(7)]
    }
}

type Log = Arc<Mutex<Vec<String>>>;

fn new_log() -> Log {
    Arc::new(Mutex::new(Vec::new()))
}

fn note(log: &Log, text: impl Into<String>) {
    log.lock().unwrap().push(text.into());
}

fn lines(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

type Registration = dyn Fn(&mut Registrar<'_>) + Send + Sync;

/// A plugin that is whatever a closure registers.
struct Scripted {
    id: NamespacedId,
    depends_on: Vec<NamespacedId>,
    register: Box<Registration>,
}

impl Plugin for Scripted {
    fn id(&self) -> NamespacedId {
        self.id.clone()
    }

    fn depends_on(&self) -> Vec<NamespacedId> {
        self.depends_on.clone()
    }

    fn register(&self, registrar: &mut Registrar<'_>) {
        (self.register)(registrar);
    }
}

fn plugin(
    name: &str,
    register: impl Fn(&mut Registrar<'_>) + Send + Sync + 'static,
) -> Box<dyn Plugin> {
    Box::new(Scripted {
        id: id(name),
        depends_on: Vec::new(),
        register: Box::new(register),
    })
}

fn plugin_depending_on(
    name: &str,
    depends_on: &[&str],
    register: impl Fn(&mut Registrar<'_>) + Send + Sync + 'static,
) -> Box<dyn Plugin> {
    Box::new(Scripted {
        id: id(name),
        depends_on: depends_on.iter().map(|name| id(name)).collect(),
        register: Box::new(register),
    })
}

struct Rig {
    server: Server,
    connector: transport::loopback::LoopbackConnector,
    block: ChannelIndex,
    malformed: Arc<AtomicU64>,
    declared: Vec<NamespacedId>,
    checked: Result<(), Vec<String>>,
    /// How many clients have joined: each logs in as an identity of its own.
    joined: u8,
}

struct Client {
    connection: LoopbackConnection,
}

impl Client {
    fn send(&mut self, message: &ClientMessage) {
        self.connection.send(message.encode()).unwrap();
    }

    fn replies(&mut self) -> Vec<String> {
        let mut replies = Vec::new();
        while let Some(frame) = self.connection.receive().unwrap_or(None) {
            if let Ok(ServerMessage::CommandReply { text }) = ServerMessage::decode(&frame) {
                replies.push(text);
            }
        }
        replies
    }
}

fn game() -> Game {
    Game::new(&[FixturePlugin::BaseBlocks])
}

fn build(
    make: impl FnOnce(ChannelIndex, ChannelIndex) -> Vec<Box<dyn Plugin>>,
) -> Result<Rig, RegistrationError> {
    build_with_roots(make, Roots::nobody())
}

fn build_with_roots(
    make: impl FnOnce(ChannelIndex, ChannelIndex) -> Vec<Box<dyn Plugin>>,
    roots: Roots,
) -> Result<Rig, RegistrationError> {
    build_in(sample_world(&game()), make, roots)
}

fn build_in(
    world: world_storage::WorldData,
    make: impl FnOnce(ChannelIndex, ChannelIndex) -> Vec<Box<dyn Plugin>>,
    roots: Roots,
) -> Result<Rig, RegistrationError> {
    build_with_lists(world, make, roots, Ops::none())
}

fn build_with_lists(
    world: world_storage::WorldData,
    make: impl FnOnce(ChannelIndex, ChannelIndex) -> Vec<Box<dyn Plugin>>,
    roots: Roots,
    ops: Ops,
) -> Result<Rig, RegistrationError> {
    let game = game();
    let layout = world.main().overrides.layout().clone();
    let block = layout.channel_index(&id("core:block")).unwrap();
    let temperature = layout.channel_index(&id("core:temperature")).unwrap();
    let host = PluginHost::new(make(block, temperature), &world)?
        .with_roots(roots)
        .with_ops(ops);
    let (malformed, declared, checked) = (
        host.malformed_messages_counter(),
        host.declared_messages(),
        host.check_messages(),
    );
    let (listener, connector) = loopback_listener();
    let server = Server::new(
        ServerConfig::new(id("test_game:game")),
        world,
        &game.registries(),
        Box::new(host),
        Box::new(listener),
    )
    .unwrap();
    Ok(Rig {
        server,
        connector,
        block,
        malformed,
        declared,
        checked,
        joined: 0,
    })
}

impl Rig {
    fn join(&mut self) -> Client {
        let mut client = Client {
            connection: self.connector.connect().unwrap(),
        };
        self.joined += 1;
        log_in(
            &mut self.server,
            &mut client.connection,
            &id("test_game:game"),
            self.joined,
        );
        client
    }

    /// The sections a save of the world would hold.
    fn save_sections(&mut self) -> Vec<Section> {
        self.server.save(&game().registries()).unwrap();
        self.server.world().opaque_sections().to_vec()
    }

    fn voxel(&mut self, channel: ChannelIndex, x: i128) -> u32 {
        self.server
            .world()
            .main()
            .overrides
            .get(channel, VoxelCoordinate::new(x, 100, 0))
    }
}

fn at(x: i128) -> VoxelCoordinate {
    VoxelCoordinate::new(x, 100, 0)
}

fn registration_error(plugins: Vec<Box<dyn Plugin>>) -> Option<RegistrationError> {
    let game = game();
    let world = sample_world(&game);
    PluginHost::new(plugins, &world).err()
}

// ---------------------------------------------------------------- the order of the tick

/// A plugin with one system, which says its name when it runs.
fn named_system(plugin_name: &'static str, spec: fn() -> SystemSpec, log: &Log) -> Box<dyn Plugin> {
    let log = Arc::clone(log);
    plugin(plugin_name, move |registrar| {
        let log = Arc::clone(&log);
        let name = registrar.plugin_id().to_string();
        registrar.system(spec(), move |_| note(&log, name.clone()));
    })
}

#[test]
fn systems_run_by_phase_then_by_what_they_declare_then_by_plugin_and_name() {
    let log = new_log();
    let plugins = vec![
        named_system(
            "test:rules_late",
            || SystemSpec::new("test:rules_late", Phase::Rules).after("test:rules_early"),
            &log,
        ),
        named_system(
            "test:rules_early",
            || SystemSpec::new("test:rules_early", Phase::Rules),
            &log,
        ),
        named_system(
            "test:settle",
            || SystemSpec::new("test:settle", Phase::Settle),
            &log,
        ),
        named_system(
            "test:physics",
            || SystemSpec::new("test:physics", Phase::Physics),
            &log,
        ),
        named_system(
            "test:decide",
            || SystemSpec::new("test:decide", Phase::Decide).before("test:controllers"),
            &log,
        ),
        named_system(
            "test:controllers",
            || SystemSpec::new("test:controllers", Phase::Controllers),
            &log,
        ),
        // Two with nothing between them: the plugin's name decides, not the order of listing.
        named_system(
            "test:z_free",
            || SystemSpec::new("test:z_free", Phase::Rules),
            &log,
        ),
        named_system(
            "test:a_free",
            || SystemSpec::new("test:a_free", Phase::Rules),
            &log,
        ),
    ];
    let mut rig = build(|_, _| plugins).unwrap();
    rig.server.step();
    assert_eq!(
        lines(&log),
        [
            "test:decide",
            "test:controllers",
            "test:physics",
            "test:settle",
            "test:a_free",
            "test:rules_early",
            "test:rules_late",
            "test:z_free"
        ]
    );
}

/// Plugins of every kind of registration, writing to one log, so that any order-dependence shows.
fn busy_plugins(log: &Log, block: ChannelIndex) -> Vec<Box<dyn Plugin>> {
    let mut plugins = Vec::new();
    for name in ["test:alpha", "test:beta", "test:gamma"] {
        let log = Arc::clone(log);
        plugins.push(plugin(name, move |registrar| {
            let short = registrar.plugin_id().to_string();
            let system_log = Arc::clone(&log);
            let system_name = short.clone();
            // Each runs after the one before in the alphabet, so that the writes of all of them to the one
            // channel are ordered.
            let mut spec =
                SystemSpec::new(&format!("{short}_system"), Phase::Rules).writes(&[block]);
            match short.as_str() {
                "test:beta" => spec = spec.after("test:alpha_system"),
                "test:gamma" => spec = spec.after("test:beta_system"),
                _ => {}
            }
            registrar.system(spec, move |context| {
                note(&system_log, format!("{system_name} system"));
                // Everyone writes a different voxel, which every handler hears of.
                let x = i128::from(system_name.len() as u8);
                context
                    .grid(GridId::MAIN)
                    .unwrap()
                    .set(block, at(x), 5)
                    .unwrap();
            });
            let handler_log = Arc::clone(&log);
            let handler_name = short.clone();
            registrar.on_channels(
                HandlerSpec::new(&format!("{short}_hears")),
                &[block],
                move |event, _| {
                    note(
                        &handler_log,
                        format!("{handler_name} heard {:?}", event.voxels),
                    )
                },
            );
            let join_log = Arc::clone(&log);
            let join_name = short.clone();
            registrar
                .on::<PlayerJoined>(HandlerSpec::new(&format!("{short}_greets")), move |_, _| {
                    note(&join_log, format!("{join_name} greets"))
                });
        }));
    }
    plugins
}

#[test]
fn the_order_does_not_depend_on_the_order_the_plugins_are_listed() {
    let runs: Vec<Vec<String>> = (0..6)
        .map(|rotation| {
            let log = new_log();
            let mut rig = build(|block, _| {
                let mut plugins = busy_plugins(&log, block);
                match rotation {
                    0 => {}
                    1 => plugins.reverse(),
                    2 => plugins.rotate_left(1),
                    3 => plugins.rotate_right(1),
                    4 => plugins.swap(0, 1),
                    _ => plugins.swap(1, 2),
                }
                plugins
            })
            .unwrap();
            let _client = rig.join();
            rig.server.step();
            lines(&log)
        })
        .collect();
    assert!(runs[0].len() > 6, "{:?}", runs[0]);
    for run in &runs[1..] {
        assert_eq!(*run, runs[0]);
    }
}

// ---------------------------------------------------------------- registration is checked

#[test]
fn plugins_that_cannot_be_registered_are_refused_with_the_reason() {
    let nothing = |_: &mut Registrar<'_>| {};
    // Two plugins with one name.
    assert_eq!(
        registration_error(vec![plugin("test:a", nothing), plugin("test:a", nothing)]),
        Some(RegistrationError::DuplicatePlugin(id("test:a")))
    );
    // A dependency that is not there, and a cycle of dependencies.
    assert_eq!(
        registration_error(vec![plugin_depending_on(
            "test:a",
            &["test:missing"],
            nothing
        )]),
        Some(RegistrationError::UnknownDependency {
            plugin: id("test:a"),
            dependency: id("test:missing")
        })
    );
    let cycle = registration_error(vec![
        plugin_depending_on("test:a", &["test:b"], nothing),
        plugin_depending_on("test:b", &["test:a"], nothing),
    ]);
    assert!(
        matches!(cycle, Some(RegistrationError::DependencyCycle(ref names)) if names.len() == 2)
    );
    // A message with two handlers, and a command registered twice.
    let message = |registrar: &mut Registrar<'_>| registrar.message::<Kind>(|_, _, _| {});
    assert_eq!(
        registration_error(vec![plugin("test:a", message), plugin("test:b", message)]),
        Some(RegistrationError::DuplicateMessage(id("test:kind")))
    );
    let command = |registrar: &mut Registrar<'_>| {
        registrar.command(
            CommandSpec::new("go", "goes").class(CommandClass::Change),
            |_, _, _| {},
        );
    };
    assert_eq!(
        registration_error(vec![plugin("test:a", command), plugin("test:b", command)]),
        Some(RegistrationError::DuplicateCommand("go".to_owned()))
    );
}

#[test]
fn systems_and_handlers_that_cannot_be_ordered_are_refused_with_the_reason() {
    let system = |spec: fn() -> SystemSpec| {
        plugin("test:p", move |registrar| registrar.system(spec(), |_| {}))
    };
    assert_eq!(
        registration_error(vec![system(
            || SystemSpec::new("test:a", Phase::Rules).after("test:nothing")
        )]),
        Some(RegistrationError::UnknownOrderingTarget {
            item: id("test:a"),
            relation: "after",
            target: id("test:nothing")
        })
    );
    // Two systems with the same name.
    assert_eq!(
        registration_error(vec![plugin("test:p", |registrar| {
            registrar.system(SystemSpec::new("test:a", Phase::Rules), |_| {});
            registrar.system(SystemSpec::new("test:a", Phase::Rules), |_| {});
        }),]),
        Some(RegistrationError::DuplicateSystem(id("test:a")))
    );
    // A cycle among systems of one phase.
    let cycle = registration_error(vec![plugin("test:p", |registrar| {
        registrar.system(
            SystemSpec::new("test:a", Phase::Rules).after("test:b"),
            |_| {},
        );
        registrar.system(
            SystemSpec::new("test:b", Phase::Rules).after("test:a"),
            |_| {},
        );
    })]);
    assert!(matches!(cycle, Some(RegistrationError::OrderingCycle(ref names)) if names.len() == 2));
    // An edge that runs against the phases: a Rules system that must run before a Physics one.
    assert_eq!(
        registration_error(vec![plugin("test:p", |registrar| {
            registrar.system(
                SystemSpec::new("test:rules", Phase::Rules).before("test:physics"),
                |_| {},
            );
            registrar.system(SystemSpec::new("test:physics", Phase::Physics), |_| {});
        })]),
        Some(RegistrationError::OrderAgainstPhase {
            item: id("test:rules"),
            relation: "before",
            target: id("test:physics")
        })
    );
    // Handlers of the same event with a name that is not one of them, and two with one name.
    assert_eq!(
        registration_error(vec![plugin("test:p", |registrar| {
            registrar.on::<PlayerLeft>(HandlerSpec::new("test:h").after("test:other"), |_, _| {});
        })]),
        Some(RegistrationError::UnknownOrderingTarget {
            item: id("test:h"),
            relation: "after",
            target: id("test:other")
        })
    );
    assert_eq!(
        registration_error(vec![plugin("test:p", |registrar| {
            registrar.on::<PlayerLeft>(HandlerSpec::new("test:h"), |_, _| {});
            registrar.on::<PlayerJoined>(HandlerSpec::new("test:h"), |_, _| {});
        })]),
        Some(RegistrationError::DuplicateHandler(id("test:h")))
    );
}

#[test]
fn two_systems_that_use_one_channel_with_no_order_between_them_are_refused_unless_both_only_read() {
    let game = game();
    let world = sample_world(&game);
    let block = world
        .main()
        .overrides
        .layout()
        .channel_index(&id("core:block"))
        .unwrap();
    let pair = move |first: SystemSpec, second: SystemSpec| {
        let (first, second) = (first.clone(), second.clone());
        vec![
            plugin("test:one", move |registrar| {
                registrar.system(first.clone(), |_| {})
            }),
            plugin("test:two", move |registrar| {
                registrar.system(second.clone(), |_| {})
            }),
        ]
    };
    let write = move |name: &str| SystemSpec::new(name, Phase::Rules).writes(&[block]);
    let read = |name: &str| SystemSpec::new(name, Phase::Rules).reads(&[block]);
    let refused = |plugins| PluginHost::new(plugins, &world).err();
    assert!(matches!(
        refused(pair(write("test:a"), write("test:b"))),
        Some(RegistrationError::AmbiguousOrder { channel, .. }) if channel == block
    ));
    assert!(matches!(
        refused(pair(write("test:a"), read("test:b"))),
        Some(RegistrationError::AmbiguousOrder { .. })
    ));
    assert!(refused(pair(read("test:a"), read("test:b"))).is_none());
    // An order between them, directly or through a third, settles it.
    assert!(refused(pair(write("test:a"), write("test:b").after("test:a"))).is_none());
    let chain = vec![plugin("test:one", move |registrar| {
        registrar.system(write("test:a"), |_| {});
        registrar.system(
            SystemSpec::new("test:middle", Phase::Rules).after("test:a"),
            |_| {},
        );
        registrar.system(write("test:b").after("test:middle"), |_| {});
    })];
    assert!(refused(chain).is_none());
}

#[test]
fn a_handler_for_an_event_nobody_defined_is_refused() {
    struct Mine;
    impl Event for Mine {
        fn id() -> NamespacedId {
            id("test:mine")
        }
    }
    assert_eq!(
        registration_error(vec![plugin("test:p", |registrar| {
            registrar.on::<Mine>(HandlerSpec::new("test:h"), |_, _| {});
        })]),
        Some(RegistrationError::UnknownEvent {
            handler: id("test:h"),
            event: id("test:mine")
        })
    );
    // Defined, it is accepted; defined twice, it is not.
    assert_eq!(
        registration_error(vec![plugin("test:p", |registrar| {
            registrar.event::<Mine>();
            registrar.on::<Mine>(HandlerSpec::new("test:h"), |_, _| {});
        })]),
        None
    );
    assert_eq!(
        registration_error(vec![plugin("test:p", |registrar| {
            registrar.event::<Mine>();
            registrar.event::<Mine>();
        })]),
        Some(RegistrationError::DuplicateEvent(id("test:mine")))
    );
}

// ---------------------------------------------------------------- events

#[test]
fn what_a_system_writes_is_heard_before_the_next_system_runs_in_the_same_tick() {
    // The way fire and light work together in Cave: fire writes, the light is told, the light runs.
    let log = new_log();
    let mut rig = build(|block, _| {
        let fire_log = Arc::clone(&log);
        let hear_log = Arc::clone(&log);
        let light_log = Arc::clone(&log);
        vec![
            plugin("test:fire", move |registrar| {
                let log = Arc::clone(&fire_log);
                registrar.system(
                    SystemSpec::new("test:fire", Phase::Rules).writes(&[block]),
                    move |context| {
                        note(&log, "fire writes");
                        let mut grid = context.grid(GridId::MAIN).unwrap();
                        grid.set(block, at(3), 7).unwrap();
                        grid.set(block, at(4), 7).unwrap();
                        grid.set(block, at(4), 7).unwrap(); // not a change
                    },
                );
            }),
            plugin("test:light", move |registrar| {
                let hear = Arc::clone(&hear_log);
                registrar.on_channels(
                    HandlerSpec::new("test:light_wakes"),
                    &[block],
                    move |event, _| {
                        note(
                            &hear,
                            format!("light wakes {:?} {:?}", event.grid, event.voxels),
                        );
                    },
                );
                let log = Arc::clone(&light_log);
                registrar.system(
                    SystemSpec::new("test:light", Phase::Rules)
                        .reads(&[block])
                        .after("test:fire"),
                    move |_| note(&log, "light runs"),
                );
            }),
        ]
    })
    .unwrap();
    rig.server.step();
    assert_eq!(
        lines(&log),
        [
            "fire writes",
            &format!("light wakes {:?} {:?}", GridId::MAIN, [at(3), at(4)]),
            "light runs"
        ]
    );
}

#[test]
fn only_the_channels_somebody_asked_for_are_reported() {
    let log = new_log();
    let mut rig = build(|block, temperature| {
        let hear = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            let hear = Arc::clone(&hear);
            registrar.on_channels(HandlerSpec::new("test:hears"), &[block], move |event, _| {
                note(&hear, format!("{:?}", event.channel));
            });
            registrar.system(
                SystemSpec::new("test:writes", Phase::Rules).writes(&[block, temperature]),
                move |context| {
                    let mut grid = context.grid(GridId::MAIN).unwrap();
                    grid.set(temperature, at(1), 3).unwrap();
                    grid.set(block, at(1), 3).unwrap();
                },
            );
        })]
    })
    .unwrap();
    let block = rig.block;
    rig.server.step();
    assert_eq!(lines(&log), [format!("{block:?}")]);
}

struct Ping;
impl Event for Ping {
    fn id() -> NamespacedId {
        id("test:ping")
    }
}

#[test]
fn what_a_handler_sends_or_writes_waits_behind_the_events_already_waiting_and_so_for_the_other_handlers_of_its_event()
 {
    let log = new_log();
    let mut rig = build(|block, _| {
        let log = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            registrar.event::<Ping>();
            let first = Arc::clone(&log);
            registrar.on::<Ping>(HandlerSpec::new("test:first"), move |_, context| {
                note(&first, "first handles ping");
                context
                    .grid(GridId::MAIN)
                    .unwrap()
                    .set(block, at(9), 1)
                    .unwrap();
            });
            let second = Arc::clone(&log);
            registrar.on::<Ping>(
                HandlerSpec::new("test:second").after("test:first"),
                move |_, _| note(&second, "second handles ping"),
            );
            let heard = Arc::clone(&log);
            registrar.on_channels(HandlerSpec::new("test:heard"), &[block], move |_, _| {
                note(&heard, "write heard");
            });
            let sender = Arc::clone(&log);
            registrar.system(
                SystemSpec::new("test:sender", Phase::Rules).writes(&[block]),
                move |context| {
                    note(&sender, "ping sent");
                    context.emit(Ping);
                },
            );
        })]
    })
    .unwrap();
    rig.server.step();
    assert_eq!(
        lines(&log),
        [
            "ping sent",
            "first handles ping",
            "second handles ping",
            "write heard"
        ]
    );
}

#[test]
fn a_loop_of_events_stops_at_the_limit_and_the_next_tick_is_free_to_run_again() {
    let count = Arc::new(Mutex::new(0usize));
    let mut rig = build(|block, _| {
        let count = Arc::clone(&count);
        vec![plugin("test:p", move |registrar| {
            let handler_count = Arc::clone(&count);
            // Every change makes another, one voxel further on: it never ends by itself.
            registrar.on_channels(
                HandlerSpec::new("test:loops"),
                &[block],
                move |event, context| {
                    *handler_count.lock().unwrap() += 1;
                    let next = at(event.voxels[0].x() + 1);
                    context
                        .grid(GridId::MAIN)
                        .unwrap()
                        .set(block, next, 2)
                        .unwrap();
                },
            );
            registrar.system(
                SystemSpec::new("test:starts", Phase::Rules).writes(&[block]),
                move |context| {
                    context
                        .grid(GridId::MAIN)
                        .unwrap()
                        .set(block, at(0), 2)
                        .unwrap();
                },
            );
        })]
    })
    .unwrap();
    rig.server.step();
    assert_eq!(*count.lock().unwrap(), CASCADE_LIMIT);
    // The tick ended, and the next one starts afresh (the system writes a voxel that is the same as
    // before, so nothing is heard; it is free to run, and the server has not hung).
    rig.server.step();
    assert_eq!(*count.lock().unwrap(), CASCADE_LIMIT);
}

struct Move(u32);
impl Event for Move {
    fn id() -> NamespacedId {
        id("test:move")
    }
}

#[test]
fn the_first_handler_in_order_to_refuse_wins_and_none_refusing_allows() {
    let verdicts = Arc::new(Mutex::new(Vec::new()));
    let mut rig = build(|_, _| {
        let verdicts = Arc::clone(&verdicts);
        vec![
            plugin("test:a", |registrar| {
                registrar.event::<Move>();
                registrar.on_ask::<Move>(HandlerSpec::new("test:a_checks"), |event, _| {
                    if event.0 > 100 {
                        Verdict::Refuse("a: too far".to_owned())
                    } else {
                        Verdict::Allow
                    }
                });
            }),
            plugin("test:b", |registrar| {
                registrar.on_ask::<Move>(HandlerSpec::new("test:b_checks"), |event, _| {
                    if event.0 > 10 {
                        Verdict::Refuse("b: too far".to_owned())
                    } else {
                        Verdict::Allow
                    }
                });
            }),
            plugin("test:asker", move |registrar| {
                let verdicts = Arc::clone(&verdicts);
                registrar.system(SystemSpec::new("test:asks", Phase::Rules), move |context| {
                    for distance in [5, 50, 500] {
                        verdicts.lock().unwrap().push(context.ask(&Move(distance)));
                    }
                });
            }),
        ]
    })
    .unwrap();
    rig.server.step();
    assert_eq!(
        *verdicts.lock().unwrap(),
        [
            Verdict::Allow,
            Verdict::Refuse("b: too far".to_owned()),
            Verdict::Refuse("a: too far".to_owned()),
        ]
    );
}

#[test]
fn an_event_nobody_answers_is_allowed() {
    let verdict = Arc::new(Mutex::new(None));
    let mut rig = build(|_, _| {
        let verdict = Arc::clone(&verdict);
        vec![plugin("test:p", move |registrar| {
            registrar.event::<Move>();
            let verdict = Arc::clone(&verdict);
            registrar.system(SystemSpec::new("test:asks", Phase::Rules), move |context| {
                *verdict.lock().unwrap() = Some(context.ask(&Move(1)));
            });
        })]
    })
    .unwrap();
    rig.server.step();
    assert_eq!(*verdict.lock().unwrap(), Some(Verdict::Allow));
}

// ---------------------------------------------------------------- declared channels

#[test]
fn a_system_that_uses_a_channel_it_did_not_declare_fails() {
    let try_system = |reads: bool, declared_write: bool, declared_read: bool| {
        let mut rig = build(|block, temperature| {
            vec![plugin("test:p", move |registrar| {
                let mut spec = SystemSpec::new("test:s", Phase::Rules);
                if declared_write {
                    spec = spec.writes(&[block]);
                }
                if declared_read {
                    spec = spec.reads(&[block]);
                }
                let _ = temperature;
                registrar.system(spec, move |context| {
                    let mut grid = context.grid(GridId::MAIN).unwrap();
                    if reads {
                        let _ = grid.get(block, at(1));
                    } else {
                        let _ = grid.set(block, at(1), 4);
                    }
                });
            })]
        })
        .unwrap();
        catch_unwind(AssertUnwindSafe(|| {
            rig.server.step();
        }))
        .is_ok()
    };
    // The check is made in debug builds, which is what tests normally are; a release build does not make it.
    if !cfg!(debug_assertions) {
        return;
    }
    assert!(!try_system(false, false, false), "an undeclared write");
    assert!(
        !try_system(false, false, true),
        "a write declared only as a read"
    );
    assert!(!try_system(true, false, false), "an undeclared read");
    assert!(try_system(false, true, false), "a declared write");
    assert!(try_system(true, false, true), "a declared read");
    assert!(try_system(true, true, false), "a read of what it writes");
}

// ---------------------------------------------------------------- messages, commands, players

#[test]
fn a_message_reaches_its_handler_with_the_client_and_the_payload_and_unknown_kinds_are_ignored() {
    let log = new_log();
    let mut rig = build(|_, _| {
        let log = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            let log = Arc::clone(&log);
            registrar.message(move |_, client, Hello(payload)| {
                note(&log, format!("{client:?} {payload:?}"));
            });
        })]
    })
    .unwrap();
    let mut client = rig.join();
    client.send(&ClientMessage::GameMessage {
        kind: id("test:hello"),
        payload: vec![1, 2, 3],
    });
    client.send(&ClientMessage::GameMessage {
        kind: id("test:other"),
        payload: vec![9],
    });
    rig.server.step();
    let heard = lines(&log);
    assert_eq!(heard.len(), 1);
    assert!(heard[0].ends_with("[1, 2, 3]"), "{heard:?}");
}

#[test]
fn a_command_gets_its_arguments_and_an_unknown_one_is_answered_with_the_usages() {
    let log = new_log();
    let mut rig = build(|_, _| {
        let log = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            let log = Arc::clone(&log);
            registrar.command(
                CommandSpec::new("tp", "teleports")
                    .class(CommandClass::Change)
                    .argument(Argument::number("x"))
                    .argument(Argument::number("y"))
                    .argument(Argument::number("z")),
                move |context, client, arguments| {
                    note(
                        &log,
                        format!(
                            "tp {} {} {}",
                            arguments.number(0),
                            arguments.number(1),
                            arguments.number(2)
                        ),
                    );
                    context.reply(client, "teleported");
                },
            );
            registrar.command(
                CommandSpec::new("fly", "flies").class(CommandClass::Change),
                |_, _, _| {},
            );
        })]
    })
    .unwrap();
    let mut client = rig.join();
    for text in ["/tp 1 2 3", "/nonsense", "", "/"] {
        client.send(&ClientMessage::Command {
            text: text.to_owned(),
        });
    }
    rig.server.step();
    assert_eq!(lines(&log), ["tp 1 2 3"]);
    assert_eq!(
        client.replies(),
        [
            "teleported",
            "unknown command; try /fly, /help [COMMAND], /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /tp X Y Z",
            "unknown command; try /fly, /help [COMMAND], /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /tp X Y Z",
            "unknown command; try /fly, /help [COMMAND], /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /tp X Y Z",
        ]
    );
}

#[test]
fn a_game_with_no_commands_says_so() {
    let mut rig = build(|_, _| vec![plugin("test:p", |_| {})]).unwrap();
    let mut client = rig.join();
    client.send(&ClientMessage::Command {
        text: "/anything".to_owned(),
    });
    rig.server.step();
    assert_eq!(client.replies(), ["this game has no commands"]);
}

#[test]
fn players_joining_and_leaving_are_events() {
    let log = new_log();
    let mut rig = build(|_, _| {
        let log = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            let joined = Arc::clone(&log);
            registrar.on::<PlayerJoined>(HandlerSpec::new("test:joined"), move |event, _| {
                note(&joined, format!("joined {}", event.client.get()));
            });
            let left = Arc::clone(&log);
            registrar.on::<PlayerLeft>(HandlerSpec::new("test:left"), move |event, _| {
                note(&left, format!("left {}", event.client.get()));
            });
        })]
    })
    .unwrap();
    let mut client = rig.join();
    client.send(&ClientMessage::Goodbye);
    rig.server.step();
    let heard = lines(&log);
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[0].starts_with("joined ") && heard[1].starts_with("left "));
}

// ---------------------------------------------------------------- minds

#[test]
fn what_a_mind_asks_for_goes_through_the_handler_a_players_message_would() {
    let log = new_log();
    let mut rig = build(|block, _| {
        let handler_log = Arc::clone(&log);
        let decide_log = Arc::clone(&log);
        let rules_log = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            let handler_log = Arc::clone(&handler_log);
            // The handler is the one validated path: it writes the world, as a message from a client may.
            registrar.message(move |context, client, Walk(payload)| {
                note(
                    &handler_log,
                    format!("walk {} for {}", payload[0], client.get()),
                );
                context
                    .grid(GridId::MAIN)
                    .unwrap()
                    .set(block, at(2), 6)
                    .unwrap();
            });
            let decide_log = Arc::clone(&decide_log);
            registrar.mind_system(
                SystemSpec::new("test:brain", Phase::Decide),
                move |context| {
                    note(
                        &decide_log,
                        format!("brain decides at {}", context.tick().get()),
                    );
                    context.push_intent(protocol::ClientId::new(7), id("test:walk"), vec![3]);
                },
            );
            let rules_log = Arc::clone(&rules_log);
            registrar.system(SystemSpec::new("test:rules", Phase::Rules), move |_| {
                note(&rules_log, "rules run");
            });
        })]
    })
    .unwrap();
    rig.server.step();
    let heard = lines(&log);
    assert_eq!(heard.len(), 3, "{heard:?}");
    assert!(heard[0].starts_with("brain decides"));
    assert_eq!(heard[1], "walk 3 for 7");
    assert_eq!(heard[2], "rules run");
    assert_eq!(rig.voxel(rig.block, 2), 6);
}

// ---------------------------------------------------------------- saving

#[test]
fn what_plugins_save_is_collected_with_its_scope() {
    let game = game();
    let world = sample_world(&game);
    let host = PluginHost::new(
        vec![
            plugin("test:a", |registrar| {
                registrar.save_section(SaveScope::Global, || {
                    vec![Section {
                        identifier: id("test:a_state"),
                        version: 1,
                        payload: vec![1],
                    }]
                });
            }),
            plugin("test:b", |registrar| {
                registrar.save_section(SaveScope::PerGrid { movable: true }, || {
                    vec![Section {
                        identifier: id("test:b_state"),
                        version: 1,
                        payload: vec![2, 2],
                    }]
                });
            }),
        ],
        &world,
    )
    .unwrap();
    let sections = host.save_sections();
    let names: Vec<String> = sections.iter().map(|s| s.identifier.to_string()).collect();
    assert_eq!(names, ["test:a_state", "test:b_state"]);
    // In the order of their names, whatever order the plugins were registered in.
    let reversed = PluginHost::new(
        vec![
            plugin("test:z", |registrar| {
                registrar.save_section(SaveScope::Global, || {
                    vec![Section {
                        identifier: id("test:zz_state"),
                        version: 1,
                        payload: vec![],
                    }]
                });
            }),
            plugin("test:a", |registrar| {
                registrar.save_section(SaveScope::Global, || {
                    vec![Section {
                        identifier: id("test:aa_state"),
                        version: 1,
                        payload: vec![],
                    }]
                });
            }),
        ],
        &world,
    )
    .unwrap();
    let names: Vec<String> = reversed
        .save_sections()
        .iter()
        .map(|s| s.identifier.to_string())
        .collect();
    assert_eq!(names, ["test:aa_state", "test:zz_state"]);
    assert_eq!(
        host.saved_state_scopes(),
        [SaveScope::Global, SaveScope::PerGrid { movable: true }]
    );
}

#[test]
fn a_plugin_is_given_the_world_it_starts_from() {
    let seen = Arc::new(Mutex::new(None));
    let game = game();
    let world = sample_world(&game);
    let seed = world.world_seed;
    let probe = Arc::clone(&seen);
    let _host = PluginHost::new(
        vec![plugin("test:p", move |registrar| {
            *probe.lock().unwrap() = Some(registrar.world().world_seed);
        })],
        &world,
    )
    .unwrap();
    assert_eq!(*seen.lock().unwrap(), Some(seed));
}

// ---------------------------------------------------------------- declared messages

#[test]
fn a_payload_that_does_not_decode_is_ignored_and_counted_and_a_good_one_is_delivered() {
    let log = new_log();
    let mut rig = build(|_, _| {
        let log = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            let log = Arc::clone(&log);
            registrar.message(move |_, client, Number(number)| {
                note(&log, format!("{} sent {number}", client.get()));
            });
        })]
    })
    .unwrap();
    let mut client = rig.join();
    for payload in [vec![1, 0, 0, 0], vec![1, 0, 0], vec![1, 0, 0, 0, 0], vec![]] {
        client.send(&ClientMessage::GameMessage {
            kind: Number::kind(),
            payload,
        });
    }
    // Another game's kind is not malformed, just not heard.
    client.send(&ClientMessage::GameMessage {
        kind: id("test:other"),
        payload: vec![9],
    });
    rig.server.step();
    assert_eq!(lines(&log).len(), 1, "{:?}", lines(&log));
    assert!(lines(&log)[0].ends_with("sent 1"));
    assert_eq!(rig.malformed.load(Ordering::Relaxed), 3);
}

#[test]
fn every_declared_message_is_tested_and_the_error_names_the_one_that_fails() {
    let good = build(|_, _| {
        vec![plugin("test:p", |registrar| {
            registrar.message::<Number>(|_, _, _| {});
            registrar.declares_message::<Flag>();
        })]
    })
    .unwrap();
    assert_eq!(good.declared, [Flag::kind(), Number::kind()]);
    assert_eq!(good.checked, Ok(()));

    let flawed = build(|_, _| {
        vec![plugin("test:p", |registrar| {
            registrar.message::<Number>(|_, _, _| {});
            registrar.declares_message::<Sloppy>();
        })]
    })
    .unwrap();
    let errors = flawed.checked.unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].contains("test:sloppy") && errors[0].contains("trailing byte"),
        "{errors:?}"
    );
}

#[test]
fn a_kind_the_server_only_sends_has_no_handler_and_cannot_be_declared_twice() {
    fn sends_only(registrar: &mut Registrar<'_>) {
        registrar.declares_message::<Kind>();
    }
    fn handles(registrar: &mut Registrar<'_>) {
        registrar.message::<Kind>(|_, _, _| {});
    }
    let registrations: [[fn(&mut Registrar<'_>); 2]; 2] =
        [[sends_only, sends_only], [sends_only, handles]];
    for pair in registrations {
        assert_eq!(
            registration_error(vec![plugin("test:a", pair[0]), plugin("test:b", pair[1])]),
            Some(RegistrationError::DuplicateMessage(Kind::kind()))
        );
    }
    // A client sending it is ignored and is not counted as malformed.
    let mut rig = build(|_, _| vec![plugin("test:p", sends_only)]).unwrap();
    let mut client = rig.join();
    client.send(&ClientMessage::GameMessage {
        kind: Kind::kind(),
        payload: vec![1],
    });
    rig.server.step();
    assert_eq!(rig.malformed.load(Ordering::Relaxed), 0);
}

// ---------------------------------------------------------------- the command registry

fn plugin_with_commands() -> Box<dyn Plugin> {
    plugin("test:p", |registrar| {
        registrar.command(
            CommandSpec::new("give", "gives a block to a player")
                .class(CommandClass::Change)
                .argument(Argument::identifier("block"))
                .argument(Argument::integer("count").optional()),
            |context, client, arguments| {
                let count = if arguments.present(1) {
                    arguments.integer(1)
                } else {
                    1
                };
                context.reply(
                    client,
                    &format!("gave {count} of {}", arguments.identifier(0)),
                );
            },
        );
        registrar.command(
            CommandSpec::new("say", "says words")
                .class(CommandClass::Change)
                .argument(Argument::rest("words")),
            |context, client, arguments| {
                context.reply(client, &arguments.rest(0).join("+"));
            },
        );
    })
}

fn replies_to(rig: &mut Rig, commands: &[&str]) -> Vec<String> {
    let mut client = rig.join();
    for text in commands {
        client.send(&ClientMessage::Command {
            text: (*text).to_owned(),
        });
    }
    rig.server.step();
    client.replies()
}

#[test]
fn the_host_checks_a_call_against_the_spec_and_answers_a_malformed_one_itself() {
    let mut rig = build(|_, _| vec![plugin_with_commands()]).unwrap();
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/give base_blocks:lamp",
                "/give base_blocks:lamp 5",
                "/give",
                "/give lamp",
                "/give a:b 1.5",
                "/give a:b 2 3",
                "/say",
                "/say a  b c",
            ]
        ),
        [
            "gave 1 of base_blocks:lamp",
            "gave 5 of base_blocks:lamp",
            "usage: /give BLOCK [COUNT]",
            "usage: /give BLOCK [COUNT]; BLOCK must be an identifier like namespace:name",
            "usage: /give BLOCK [COUNT]; COUNT must be a whole number",
            "usage: /give BLOCK [COUNT]",
            "usage: /say WORDS...",
            "a+b+c",
        ]
    );
}

#[test]
fn help_lists_every_command_or_explains_one() {
    let mut rig = build(|_, _| vec![plugin_with_commands()]).unwrap();
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/help",
                "/help say",
                "help /give",
                "/help nothing",
                "/help a b"
            ]
        ),
        [
            "/give BLOCK [COUNT]: gives a block to a player",
            "/help [COMMAND]: lists the commands; /help NAME says what one does",
            "/say WORDS...: says words",
            "/screen dismiss: deals with screens others have shown you",
            "/shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls: says who may call and change the functions scripts share, and calls one",
            "/shared_variable grant|revoke|list|rules|why: says who may use the variables scripts share",
            "/say WORDS...: says words",
            "/give BLOCK [COUNT]: gives a block to a player",
            "there is no command nothing; /help lists them",
            "/help [COMMAND]: lists the commands; /help NAME says what one does",
        ]
    );
}

/// A command with subcommands, two deep: `/zone` alone, `list`, `go NAME`, and `mark` with `add N` and `remove N`.
fn plugin_with_a_tree() -> Box<dyn Plugin> {
    plugin("test:p", |registrar| {
        registrar.command(
            CommandSpec::new("zone", "works with zones")
                .class(CommandClass::Read)
                .runs_alone()
                .subcommand(CommandSpec::new("list", "lists the zones"))
                .subcommand(
                    CommandSpec::new("go", "goes to a zone")
                        .class(CommandClass::Change)
                        .argument(Argument::word("name")),
                )
                .subcommand(
                    CommandSpec::new("mark", "marks zones")
                        .class(CommandClass::Change)
                        .subcommand(
                            CommandSpec::new("add", "marks a zone")
                                .argument(Argument::integer("n")),
                        )
                        .subcommand(
                            CommandSpec::new("remove", "unmarks a zone")
                                .class(CommandClass::Permission)
                                .argument(Argument::integer("n")),
                        ),
                ),
            |context, client, arguments| {
                let which = arguments.subcommand().join(" ");
                let text = match arguments.subcommand() {
                    ["go"] => format!("{which} {}", arguments.word(0)),
                    ["mark", _] => format!("{which} {}", arguments.integer(0)),
                    _ => format!("[{which}]"),
                };
                context.reply(client, &text);
            },
        );
    })
}

const ZONE_USAGE: &str =
    "usage: /zone, /zone list, /zone go NAME, /zone mark add N, /zone mark remove N";

#[test]
fn a_command_goes_down_its_subcommands_and_its_arguments_are_those_of_the_one_it_ends_at() {
    let mut rig = build(|_, _| vec![plugin_with_a_tree()]).unwrap();
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/zone",
                "/zone list",
                "/zone go moon",
                "/zone mark add 5",
                "/zone mark remove -2",
            ]
        ),
        ["[]", "[list]", "go moon", "mark add 5", "mark remove -2"]
    );
}

#[test]
fn a_word_that_is_no_subcommand_and_a_node_that_is_not_finished_are_answered_with_the_usage_of_the_node_got_to()
 {
    let mut rig = build(|_, _| vec![plugin_with_a_tree()]).unwrap();
    let mark = "usage: /zone mark add N, /zone mark remove N";
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/zone fly",
                "/zone go",
                "/zone go a b",
                "/zone list now",
                "/zone mark",
                "/zone mark add",
                "/zone mark fly 1",
                "/zone mark add x",
                "/zone mark remove 1.5",
            ]
        ),
        [
            ZONE_USAGE,
            "usage: /zone go NAME",
            "usage: /zone go NAME",
            "usage: /zone list",
            mark,
            "usage: /zone mark add N",
            mark,
            "usage: /zone mark add N; N must be a whole number",
            "usage: /zone mark remove N; N must be a whole number",
        ]
    );
}

#[test]
fn a_command_that_has_subcommands_and_does_not_run_alone_answers_a_bare_call_with_its_usage() {
    let mut rig = build(|_, _| {
        vec![plugin("test:p", |registrar| {
            registrar.command(
                CommandSpec::new("pen", "works with pens")
                    .class(CommandClass::Change)
                    .subcommand(CommandSpec::new("up", "lifts it"))
                    .subcommand(CommandSpec::new("down", "lowers it")),
                |context, client, arguments| {
                    context.reply(client, &format!("{:?}", arguments.subcommand()));
                },
            );
        })]
    })
    .unwrap();
    assert_eq!(
        replies_to(&mut rig, &["/pen", "/pen up", "/pen sideways", "/nonsense"]),
        [
            "usage: /pen up, /pen down",
            "[\"up\"]",
            "usage: /pen up, /pen down",
            "unknown command; try /help [COMMAND], /pen up|down, /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why",
        ]
    );
}

#[test]
fn help_comes_from_the_tree_for_a_command_a_subcommand_and_one_below_it() {
    let mut rig = build(|_, _| vec![plugin_with_a_tree()]).unwrap();
    let help = "/help [COMMAND]: lists the commands; /help NAME says what one does";
    let zone = [
        "/zone [list|go|mark]: works with zones",
        "/zone list: lists the zones",
        "/zone go NAME: goes to a zone",
        "/zone mark add|remove: marks zones",
        "/zone mark add N: marks a zone",
        "/zone mark remove N: unmarks a zone",
    ];
    // every command in a line of its own
    let screen = "/screen dismiss: deals with screens others have shown you";
    let functions = "/shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls: says who may call and change the functions scripts share, and calls one";
    let shared = "/shared_variable grant|revoke|list|rules|why: says who may use the variables scripts share";
    assert_eq!(
        replies_to(&mut rig, &["/help"]),
        [help, screen, functions, shared, zone[0]]
    );
    // one command: a line for it and one for each subcommand below it
    assert_eq!(replies_to(&mut rig, &["/help zone"]), zone);
    assert_eq!(replies_to(&mut rig, &["/help zone mark"]), zone[3..]);
    assert_eq!(replies_to(&mut rig, &["/help zone mark add"]), [zone[4]]);
    assert_eq!(replies_to(&mut rig, &["/help zone go"]), [zone[2]]);
    assert_eq!(
        replies_to(&mut rig, &["/help zone nothing", "/nonsense"]),
        [
            help,
            "unknown command; try /help [COMMAND], /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /zone [list|go|mark]",
        ]
    );
}

#[test]
fn every_command_and_subcommand_has_an_id_in_its_pack_and_a_class_that_a_subcommand_may_take_from_above()
 {
    let host = PluginHost::new(vec![plugin_with_a_tree()], &sample_world(&game())).unwrap();
    let nodes: Vec<(String, Option<CommandClass>, bool)> = host
        .command_nodes()
        .iter()
        .map(|node| (node.id.to_string(), node.class, node.runs))
        .collect();
    let read = Some(CommandClass::Read);
    let change = Some(CommandClass::Change);
    let permission = Some(CommandClass::Permission);
    assert_eq!(
        nodes,
        [
            ("engine:help".to_owned(), read, true),
            // `/perm`, the host's own too: all of it is about permissions
            ("engine:perm".to_owned(), permission, true),
            ("engine:perm.become_root".to_owned(), permission, true),
            ("engine:perm.group".to_owned(), permission, false),
            ("engine:perm.group.add".to_owned(), permission, true),
            ("engine:perm.group.remove".to_owned(), permission, true),
            ("engine:perm.group.members".to_owned(), read, true),
            ("engine:perm.group.list".to_owned(), read, true),
            ("engine:perm.group.create".to_owned(), permission, true),
            ("engine:perm.group.delete".to_owned(), permission, true),
            ("engine:perm.group.manage".to_owned(), permission, true),
            ("engine:perm.group.unmanage".to_owned(), permission, true),
            ("engine:perm.grant".to_owned(), permission, true),
            ("engine:perm.deny".to_owned(), permission, true),
            ("engine:perm.revoke".to_owned(), permission, true),
            ("engine:perm.ban".to_owned(), permission, true),
            ("engine:perm.unban".to_owned(), permission, true),
            // the questions only read
            ("engine:perm.why".to_owned(), read, true),
            ("engine:perm.what".to_owned(), read, true),
            ("engine:perm.who".to_owned(), read, true),
            ("engine:perm.rules".to_owned(), read, true),
            ("engine:perm.log".to_owned(), read, true),
            // `/shared_function` and `/shared_variable`, the host's own too: they read, and their changes of grants are about
            // permissions; `call` makes something happen, as code does
            // `/screen`, the host's own as well
            (
                "engine:screen".to_owned(),
                Some(CommandClass::Change),
                false,
            ),
            (
                "engine:screen.dismiss".to_owned(),
                Some(CommandClass::Change),
                true,
            ),
            ("engine:shared_function".to_owned(), read, false),
            (
                "engine:shared_function.call".to_owned(),
                Some(CommandClass::Automation),
                true,
            ),
            ("engine:shared_function.grant".to_owned(), permission, true),
            ("engine:shared_function.revoke".to_owned(), permission, true),
            ("engine:shared_function.mark".to_owned(), permission, true),
            ("engine:shared_function.unmark".to_owned(), permission, true),
            ("engine:shared_function.lend".to_owned(), permission, true),
            (
                "engine:shared_function.take_back".to_owned(),
                permission,
                true,
            ),
            ("engine:shared_function.list".to_owned(), read, true),
            ("engine:shared_function.rules".to_owned(), read, true),
            ("engine:shared_function.why".to_owned(), read, true),
            ("engine:shared_function.calls".to_owned(), read, true),
            ("engine:shared_variable".to_owned(), read, false),
            ("engine:shared_variable.grant".to_owned(), permission, true),
            ("engine:shared_variable.revoke".to_owned(), permission, true),
            ("engine:shared_variable.list".to_owned(), read, true),
            ("engine:shared_variable.rules".to_owned(), read, true),
            ("engine:shared_variable.why".to_owned(), read, true),
            //`/zone` runs alone and reads; `list` takes that; `go` and `mark` change; `add` takes that and `remove` grants
            ("test:zone".to_owned(), read, true),
            ("test:zone.list".to_owned(), read, true),
            ("test:zone.go".to_owned(), change, true),
            ("test:zone.mark".to_owned(), change, false),
            ("test:zone.mark.add".to_owned(), change, true),
            ("test:zone.mark.remove".to_owned(), permission, true),
            // running code, observing other players from it and creating shared variables are permissions that no
            // command carries
            (
                "engine:script.run".to_owned(),
                Some(CommandClass::Automation),
                true
            ),
            ("engine:script.observe_other_players".to_owned(), read, true),
            (
                "engine:script.create_shared_variables".to_owned(),
                Some(CommandClass::Automation),
                true
            ),
            (
                "engine:script.create_shared_functions".to_owned(),
                Some(CommandClass::Automation),
                true
            ),
            (
                "engine:script.show_screens_to_others".to_owned(),
                Some(CommandClass::Automation),
                true,
            ),
        ]
    );
}

#[test]
fn a_command_the_server_runs_with_no_class_stops_the_host_from_starting_and_names_it() {
    let no_class = |registrar: &mut Registrar<'_>| {
        registrar.command(CommandSpec::new("loose", "has none"), |_, _, _| {});
    };
    assert_eq!(
        registration_error(vec![plugin("test:a", no_class)]),
        Some(RegistrationError::CommandWithoutClass(
            "test:loose".to_owned()
        ))
    );
    // a subcommand that no class reaches is named by its whole id
    let one_child_without = |registrar: &mut Registrar<'_>| {
        registrar.command(
            CommandSpec::new("tree", "has a branch")
                .subcommand(CommandSpec::new("left", "").class(CommandClass::Read))
                .subcommand(CommandSpec::new("right", "")),
            |_, _, _| {},
        );
    };
    assert_eq!(
        registration_error(vec![plugin("test:a", one_child_without)]),
        Some(RegistrationError::CommandWithoutClass(
            "test:tree.right".to_owned()
        ))
    );
    // a command with subcommands that does not run alone needs no class of its own when each below it has one
    let classed_below = |registrar: &mut Registrar<'_>| {
        registrar.command(
            CommandSpec::new("tree", "has a branch")
                .subcommand(CommandSpec::new("left", "").class(CommandClass::Read))
                .subcommand(CommandSpec::new("right", "").class(CommandClass::Change)),
            |_, _, _| {},
        );
    };
    assert_eq!(
        registration_error(vec![plugin("test:a", classed_below)]),
        None
    );
    // the window's commands, typed with a dot, are not asked of the server's permissions
    let window = |registrar: &mut Registrar<'_>| {
        registrar.command(CommandSpec::new("look", "").with_prefix('.'), |_, _, _| {});
    };
    assert_eq!(registration_error(vec![plugin("test:a", window)]), None);
}

#[test]
fn help_belongs_to_the_host_and_a_game_without_commands_has_none() {
    let help = |registrar: &mut Registrar<'_>| {
        registrar.command(
            CommandSpec::new("help", "my own").class(CommandClass::Change),
            |_, _, _| {},
        );
    };
    assert_eq!(
        registration_error(vec![plugin("test:a", help)]),
        Some(RegistrationError::DuplicateCommand("help".to_owned()))
    );
    let mut rig = build(|_, _| vec![plugin("test:p", |_| {})]).unwrap();
    assert_eq!(
        replies_to(&mut rig, &["/help"]),
        ["this game has no commands"]
    );
}

// ---------------------------------------------------------------- holes in a command line (scripting spec 4)

/// Commands that give values, so that holes have something to be worth, and write down which ran.
fn plugin_with_values(log: &Log) -> Box<dyn Plugin> {
    let log = Arc::clone(log);
    plugin("test:values", move |registrar| {
        let gives = |name: &'static str, value: CommandValue| {
            let log = Arc::clone(&log);
            (
                CommandSpec::new(name, "gives a value").class(CommandClass::Change),
                move |context: &mut plugin_host::Context<'_>,
                      _: protocol::ClientId,
                      _: &plugin_host::Arguments<'_>| {
                    note(&log, name);
                    context.give(value.clone());
                },
            )
        };
        let text = |text: &str| CommandValue::Text(text.to_owned());
        for (spec, run) in [
            gives("two", CommandValue::Integer(2)),
            gives("half", CommandValue::Float(0.5)),
            gives("yes", CommandValue::Bool(true)),
            gives("name", text("Alex")),
            gives("pair", text("1 2")),
            gives("five_as_text", text("5")),
            gives("empty", text("")),
            gives("braces", text(r"{/two} \ }")),
            gives("nothing", CommandValue::None),
        ] {
            registrar.command(spec, run);
        }
        let broken_log = Arc::clone(&log);
        registrar.command(
            CommandSpec::new("broken", "fails").class(CommandClass::Change),
            move |context, _, _| {
                note(&broken_log, "broken");
                context.fail("it broke");
            },
        );
        let chatty_log = Arc::clone(&log);
        registrar.command(
            CommandSpec::new("chatty", "replies and gives").class(CommandClass::Change),
            move |context, client, _| {
                note(&chatty_log, "chatty");
                context.reply(client, "hello");
                context.give(CommandValue::Text("x".to_owned()));
            },
        );
        registrar.command(
            CommandSpec::new("go", "takes a number")
                .class(CommandClass::Change)
                .argument(Argument::number("x")),
            |context, client, arguments| {
                context.reply(client, &format!("go {}", arguments.number(0)))
            },
        );
        registrar.command(
            CommandSpec::new("pick", "takes a word")
                .class(CommandClass::Change)
                .argument(Argument::word("word")),
            |context, client, arguments| {
                context.reply(client, &format!("pick {}", arguments.word(0)))
            },
        );
    })
}

fn rig_with_values() -> (Rig, Log) {
    let log = new_log();
    let rig = build(|_, _| vec![plugin_with_commands(), plugin_with_values(&log)]).unwrap();
    (rig, log)
}

#[test]
fn a_hole_inside_the_rest_of_a_command_is_pasted_as_text_and_its_words_are_words() {
    let (mut rig, _) = rig_with_values();
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/say {/two}",
                "/say a{/name}b",
                "/say {/pair} end",
                "/say x{/pair}y",
                "/say {/half} {/yes} {/nothing}",
                "say {/two}",
            ]
        ),
        ["2", "aAlexb", "1+2+end", "x1+2y", "0.5+True+None", "2"]
    );
}

#[test]
fn a_hole_that_is_a_whole_argument_fills_a_slot_with_a_value_of_the_right_kind() {
    let (mut rig, _) = rig_with_values();
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/give base_blocks:lamp {/two}",
                "/go {/two}",
                "/go {/half}",
                "/pick {/name}",
            ]
        ),
        ["gave 2 of base_blocks:lamp", "go 2", "go 0.5", "pick Alex"]
    );
}

#[test]
fn a_value_of_the_wrong_kind_is_refused_and_names_the_slot_and_the_hole() {
    let (mut rig, _) = rig_with_values();
    // the hole ran before the command was refused, and the answer says so
    let ran = " (1 hole before it already ran and is not undone)";
    let expected = [
        "usage: /give BLOCK [COUNT]; COUNT must be a whole number, and hole 1 (at character 11) gave a number with a fraction",
        "usage: /give BLOCK [COUNT]; COUNT must be a whole number, and hole 1 (at character 11) gave text",
        "usage: /give BLOCK [COUNT]; COUNT must be a whole number, and hole 1 (at character 11) gave text",
        "usage: /give BLOCK [COUNT]; BLOCK must be an identifier like namespace:name, and hole 1 (at character 7) gave text",
        "usage: /go X; X must be a number, and hole 1 (at character 5) gave a truth value (True or False)",
        "usage: /go X; X must be a number, and hole 1 (at character 5) gave text",
        "usage: /pick WORD; WORD must be a word, and hole 1 (at character 7) gave a whole number",
        "usage: /pick WORD; WORD must be a word, and hole 1 (at character 7) gave text that is empty or holds a blank or control character",
    ];
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/give a:b {/half}",
                "/give a:b {/name}",
                "/give a:b {/five_as_text}",
                "/give {/name}",
                "/go {/yes}",
                "/go {/name}",
                "/pick {/two}",
                "/pick {/pair}",
            ]
        ),
        expected.map(|reply| format!("{reply}{ran}")),
        "nothing is converted by guessing: the text 5 is not a whole number, and text with a space is not a word"
    );
}

#[test]
fn a_hole_joined_to_text_cannot_fill_a_slot_that_is_not_the_rest() {
    let (mut rig, _) = rig_with_values();
    assert_eq!(
        replies_to(&mut rig, &["/give a:b 1{/two}", "/go {/two}{/two}"]),
        [
            "usage: /give BLOCK [COUNT]; COUNT is made of text and a hole, and only the argument that takes the rest can be (1 hole before it already ran and is not undone)",
            "usage: /go X; X is made of text and a hole, and only the argument that takes the rest can be (2 holes before it already ran and are not undone)",
        ]
    );
}

#[test]
fn a_rest_that_needs_a_word_and_gets_none_is_answered_with_the_usage() {
    let (mut rig, _) = rig_with_values();
    assert_eq!(
        replies_to(&mut rig, &["/say {/empty}", "/say a {/empty}"]),
        [
            "usage: /say WORDS... (1 hole before it already ran and is not undone)",
            "a"
        ]
    );
}

#[test]
fn a_failing_hole_stops_the_line_and_says_which_hole_and_what_already_ran() {
    let (mut rig, log) = rig_with_values();
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/say a {/broken} {/two}",
                "/say {/name} {/broken}",
                "/say {/nonsense}"
            ]
        ),
        [
            "hole 1 (at character 8): it broke",
            "hole 2 (at character 14): it broke (1 hole before it already ran and is not undone)",
            "hole 1 (at character 6): unknown command; try /braces, /broken, /chatty, /empty, /five_as_text, /give BLOCK [COUNT], /go X, /half, /help [COMMAND], /name, /nothing, /pair, /pick WORD, /say WORDS..., /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /two, /yes",
        ]
    );
    // `say` never ran, and the hole after the failing one never ran
    assert_eq!(lines(&log), ["broken", "name", "broken"]);
}

#[test]
fn a_command_that_fails_after_its_holes_ran_says_so() {
    let (mut rig, _) = rig_with_values();
    assert_eq!(
        replies_to(&mut rig, &["/go {/half} {/two}"]),
        ["usage: /go X (2 holes before it already ran and are not undone)"]
    );
}

#[test]
fn what_a_nested_command_says_is_said_and_each_command_gives_only_its_own_value() {
    let (mut rig, log) = rig_with_values();
    assert_eq!(
        replies_to(
            &mut rig,
            &[
                "/say {/chatty}",
                "/say {/two} {/nothing}",
                "/say {/help say}"
            ]
        ),
        ["hello", "x", "2+None", "/say WORDS...: says words", "None"]
    );
    assert_eq!(lines(&log), ["chatty", "two", "nothing"]);
}

#[test]
fn what_a_hole_gives_is_never_read_as_a_hole() {
    let (mut rig, log) = rig_with_values();
    assert_eq!(replies_to(&mut rig, &["/say {/braces}"]), [r"{/two}+\+}"]);
    assert_eq!(
        lines(&log),
        ["braces"],
        "the braces in what it gave ran nothing"
    );
}

#[test]
fn escapes_keep_a_brace_or_a_backslash_as_text() {
    let (mut rig, log) = rig_with_values();
    assert_eq!(
        replies_to(&mut rig, &[r"/say \{/two\} a\\b \n"]),
        [r"{/two}+a\b+\n"]
    );
    assert!(lines(&log).is_empty());
}

#[test]
fn a_line_with_a_hole_that_is_not_closed_or_that_the_server_cannot_run_is_answered_with_why() {
    let (mut rig, _) = rig_with_values();
    let replies = replies_to(
        &mut rig,
        &["/say {/two", "/say {.name}", "/say {>1+1}", "/say {*a}"],
    );
    assert_eq!(replies.len(), 4);
    assert!(
        replies[0].starts_with("the hole that opens at character 6 is never closed"),
        "{}",
        replies[0]
    );
    assert_eq!(
        replies[1],
        "hole 1 (at character 6): a command of the window can only be run by the window, before the line is sent"
    );
    assert_eq!(
        replies[2],
        "hole 1 (at character 6): you may not use code: it is for ops"
    );
    assert!(
        replies[3].starts_with("{* and {** at character 6 are kept"),
        "{}",
        replies[3]
    );
}

#[test]
fn the_name_of_a_command_cannot_be_a_hole() {
    let (mut rig, log) = rig_with_values();
    assert_eq!(
        replies_to(&mut rig, &["/{/name} a"]),
        [
            "a hole cannot be the name of a command: holes are for the words after it (1 hole before it already ran and is not undone)"
        ]
    );
    assert_eq!(lines(&log), ["name"]);
}

// ---------------------------------------------------------------- entities

/// A component that is one number.
#[derive(Debug, PartialEq)]
struct Health(u32);

impl Message for Health {
    fn kind() -> NamespacedId {
        id("test:health")
    }
    fn encode(&self) -> Vec<u8> {
        self.0.to_le_bytes().to_vec()
    }
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let value = reader.read_u32()?;
        reader.finish()?;
        Ok(Self(value))
    }
    fn samples() -> Vec<Self> {
        vec![Self(0), Self(u32::MAX)]
    }
}

/// A component of another sort, which the systems below use to be unordered without clashing.
#[derive(Debug, PartialEq)]
struct Mood(u8);

impl Message for Mood {
    fn kind() -> NamespacedId {
        id("test:mood")
    }
    fn encode(&self) -> Vec<u8> {
        vec![self.0]
    }
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        match payload {
            [value] => Ok(Self(*value)),
            _ => Err(DecodeError::Invalid("a mood is one byte")),
        }
    }
    fn samples() -> Vec<Self> {
        vec![Self(0)]
    }
}

fn cow() -> EntityKindSpec {
    EntityKindSpec::new("test:cow")
        .component(Health(10), true)
        .component(Mood(0), false)
}

fn pose_at(x: f64) -> EntityPose {
    EntityPose::new(
        GridId::MAIN,
        WorldPosition::new(BrickCoordinate::new(0, 0, 0), [x, 5.0, 5.0]),
        Orientation::IDENTITY,
    )
}

/// A plugin that declares the cow kind and has one system of this spec that runs `body`.
fn herder(
    name: &'static str,
    spec: fn() -> SystemSpec,
    body: impl FnMut(&mut plugin_host::Context<'_>) + Send + Sync + Clone + 'static,
) -> Box<dyn Plugin> {
    plugin(name, move |registrar| {
        if name == "test:herd" {
            registrar.entity_kind(cow());
        }
        registrar.system(spec(), body.clone());
    })
}

#[test]
fn plugins_declare_kinds_and_items_and_the_game_gets_them_all() {
    let host = PluginHost::new(
        vec![
            plugin("test:a", |registrar| {
                registrar.entity_kind(cow());
                registrar.item(ItemSpec::new("test:stone", 64));
            }),
            plugin("test:b", |registrar| {
                registrar.entity_kind(EntityKindSpec::new("test:pig"));
                registrar.item(ItemSpec::new("test:wood", 16));
            }),
        ],
        &sample_world(&game()),
    )
    .unwrap();
    let catalog = GameLogic::entity_catalog(&host);
    let kinds: Vec<String> = catalog.kinds.iter().map(|s| s.id().to_string()).collect();
    let items: Vec<(String, u32)> = catalog
        .items
        .iter()
        .map(|s| (s.id().to_string(), s.max_stack()))
        .collect();
    assert_eq!(kinds, ["test:cow", "test:pig"]);
    assert_eq!(
        items,
        [("test:stone".to_owned(), 64), ("test:wood".to_owned(), 16)]
    );
}

#[test]
fn a_kind_or_an_item_declared_twice_is_refused() {
    let kind = |registrar: &mut Registrar<'_>| registrar.entity_kind(cow());
    assert_eq!(
        registration_error(vec![plugin("test:a", kind), plugin("test:b", kind)]),
        Some(RegistrationError::DuplicateEntityKind(id("test:cow")))
    );
    let item = |registrar: &mut Registrar<'_>| registrar.item(ItemSpec::new("test:stone", 64));
    assert_eq!(
        registration_error(vec![plugin("test:a", item), plugin("test:b", item)]),
        Some(RegistrationError::DuplicateItem(id("test:stone")))
    );
}

#[test]
fn a_system_makes_and_removes_entities_and_handlers_hear_of_each_with_the_world_as_it_then_is() {
    let log = new_log();
    let mut rig = build(|_, _| {
        let handler_log = Arc::clone(&log);
        let system_log = Arc::clone(&log);
        let herd = herder(
            "test:herd",
            || SystemSpec::new("test:herd_move", Phase::Rules).writes_entities(),
            move |context| {
                let tick = context.tick().get();
                if tick == 1 {
                    let id = context
                        .spawn(&id("test:cow"), pose_at(3.0), ComponentBag::new())
                        .unwrap();
                    note(&system_log, format!("spawned {}", id.get()));
                } else if tick == 3 {
                    let gone = context.despawn(EntityId::new(1));
                    note(&system_log, format!("despawned {}", gone.is_some()));
                }
            },
        );
        let listener = plugin("test:listener", move |registrar| {
            let log = Arc::clone(&handler_log);
            registrar.on::<EntitySpawned>(
                HandlerSpec::new("test:heard_spawn"),
                move |event, context| {
                    note(
                        &log,
                        format!(
                            "heard spawn {} {} present={}",
                            event.id.get(),
                            event.kind,
                            context.entity(event.id).is_some()
                        ),
                    );
                },
            );
            let log = Arc::clone(&handler_log);
            registrar.on::<EntityDespawned>(
                HandlerSpec::new("test:heard_despawn"),
                move |event, context| {
                    note(
                        &log,
                        format!(
                            "heard despawn {} {} present={}",
                            event.id.get(),
                            event.kind,
                            context.entity(event.id).is_some()
                        ),
                    );
                },
            );
        });
        vec![herd, listener]
    })
    .unwrap();
    for _ in 0..4 {
        rig.server.step();
    }
    assert_eq!(
        lines(&log),
        [
            "spawned 1",
            "heard spawn 1 test:cow present=true",
            "despawned true",
            "heard despawn 1 test:cow present=false",
        ]
    );
    assert!(rig.server.world().entities().is_empty());
}

#[test]
fn components_are_read_and_set_and_entities_are_found_through_the_context() {
    let log = new_log();
    let mut rig = build(|_, _| {
        let system_log = Arc::clone(&log);
        vec![herder(
            "test:herd",
            || {
                SystemSpec::new("test:herd_check", Phase::Rules)
                    .writes_entities()
                    .writes_component::<Health>()
                    .reads_component::<Mood>()
            },
            move |context| {
                if context.tick().get() != 1 {
                    return;
                }
                let near = context
                    .spawn(&id("test:cow"), pose_at(3.0), ComponentBag::new())
                    .unwrap();
                let far = context
                    .spawn(&id("test:cow"), pose_at(20.0), ComponentBag::new())
                    .unwrap();
                context.set_component(far, &Health(2)).unwrap();
                note(
                    &system_log,
                    format!(
                        "{:?} {:?} {:?}",
                        context.component::<Health>(near).unwrap(),
                        context.component::<Health>(far).unwrap(),
                        context.component::<Mood>(near).unwrap()
                    ),
                );
                let centre = pose_at(0.0).position;
                note(
                    &system_log,
                    format!("{:?}", context.entities_near(GridId::MAIN, centre, 5.0)),
                );
                context.set_pose(near, pose_at(19.0)).unwrap();
                note(
                    &system_log,
                    format!("{:?}", context.entities_near(GridId::MAIN, centre, 5.0)),
                );
            },
        )]
    })
    .unwrap();
    rig.server.step();
    assert_eq!(
        lines(&log),
        [
            "Some(Health(10)) Some(Health(2)) Some(Mood(0))",
            "[EntityId(1)]",
            "[]",
        ]
    );
}

#[test]
fn a_system_that_uses_what_it_did_not_declare_about_entities_fails() {
    // The check is made in debug builds, which is what tests normally are; a release build does not make it.
    if !cfg!(debug_assertions) {
        return;
    }
    // (declares entities, declares the health component for writing, declares the mood for reading)
    let try_system = |entities: bool, health: bool, mood: bool| {
        let mut rig = build(|_, _| {
            // A plain function cannot capture the flags, so each case has a spec of its own.
            let spec: fn() -> SystemSpec = if entities && health && mood {
                || {
                    SystemSpec::new("test:s", Phase::Rules)
                        .writes_entities()
                        .writes_component::<Health>()
                        .reads_component::<Mood>()
                }
            } else if !entities {
                || SystemSpec::new("test:s", Phase::Rules).writes_component::<Health>()
            } else if !health {
                || SystemSpec::new("test:s", Phase::Rules).writes_entities()
            } else {
                || {
                    SystemSpec::new("test:s", Phase::Rules)
                        .writes_entities()
                        .writes_component::<Health>()
                }
            };
            vec![herder("test:herd", spec, |context| {
                let id = context
                    .spawn(&id("test:cow"), pose_at(1.0), ComponentBag::new())
                    .unwrap();
                context.set_component(id, &Health(1)).unwrap();
                let _ = context.component::<Mood>(id);
            })]
        })
        .unwrap();
        catch_unwind(AssertUnwindSafe(|| {
            rig.server.step();
        }))
        .is_ok()
    };
    assert!(try_system(true, true, true), "everything declared");
    assert!(
        !try_system(false, true, true),
        "making an entity undeclared"
    );
    assert!(
        !try_system(true, false, true),
        "setting a component undeclared"
    );
    assert!(
        !try_system(true, true, false),
        "reading a component undeclared"
    );
}

#[test]
fn a_component_declared_only_for_reading_cannot_be_written() {
    if !cfg!(debug_assertions) {
        return;
    }
    let mut rig = build(|_, _| {
        vec![herder(
            "test:herd",
            || {
                SystemSpec::new("test:s", Phase::Rules)
                    .writes_entities()
                    .reads_component::<Health>()
            },
            |context| {
                let cow = context
                    .spawn(&id("test:cow"), pose_at(1.0), ComponentBag::new())
                    .unwrap();
                // Reading is declared, so this is fine; writing is not.
                context.component::<Health>(cow).unwrap();
                context.set_component(cow, &Health(1)).unwrap();
            },
        )]
    })
    .unwrap();
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            rig.server.step();
        }))
        .is_err()
    );
}

#[test]
fn systems_that_use_one_component_with_no_order_between_them_are_refused() {
    let writer = |name: &'static str| {
        plugin(name, |registrar| {
            registrar.system(
                SystemSpec::new(&format!("{}_s", registrar.plugin_id()), Phase::Rules)
                    .writes_component::<Health>(),
                |_| {},
            );
        })
    };
    let reader = |name: &'static str| {
        plugin(name, |registrar| {
            registrar.system(
                SystemSpec::new(&format!("{}_s", registrar.plugin_id()), Phase::Rules)
                    .reads_component::<Health>(),
                |_| {},
            );
        })
    };
    let conflict = |a, b| match registration_error(vec![a, b]) {
        Some(RegistrationError::AmbiguousComponentOrder { component, .. }) => Some(component),
        other => {
            assert!(other.is_none(), "{other:?}");
            None
        }
    };
    assert_eq!(
        conflict(writer("test:a"), reader("test:b")),
        Some(id("test:health"))
    );
    assert_eq!(
        conflict(writer("test:a"), writer("test:b")),
        Some(id("test:health"))
    );
    assert_eq!(
        conflict(reader("test:a"), reader("test:b")),
        None,
        "two readers do not clash"
    );

    // Entities as a whole are a resource too: making them and looking for them are ordered.
    let maker = plugin("test:maker", |registrar| {
        registrar.system(
            SystemSpec::new("test:make", Phase::Rules).writes_entities(),
            |_| {},
        );
    });
    let finder = plugin("test:finder", |registrar| {
        registrar.system(
            SystemSpec::new("test:find", Phase::Rules).reads_entities(),
            |_| {},
        );
    });
    assert_eq!(conflict(maker, finder), Some(id("engine:entities")));

    // Another component does not clash, and an order between the two settles it.
    let mood_writer = plugin("test:c", |registrar| {
        registrar.system(
            SystemSpec::new("test:c_s", Phase::Rules).writes_component::<Mood>(),
            |_| {},
        );
    });
    assert_eq!(conflict(writer("test:a"), mood_writer), None);
    let ordered_reader = plugin("test:d", |registrar| {
        registrar.system(
            SystemSpec::new("test:d_s", Phase::Rules)
                .reads_component::<Health>()
                .after("test:a_s"),
            |_| {},
        );
    });
    assert_eq!(conflict(writer("test:a"), ordered_reader), None);
}

#[test]
fn the_order_the_plugins_are_listed_in_does_not_change_which_entity_gets_which_id() {
    let kinds_by_id = |reverse: bool| {
        let mut plugins = vec![
            plugin("test:a", |registrar| {
                registrar.entity_kind(EntityKindSpec::new("test:cow"));
                registrar.system(
                    SystemSpec::new("test:a_s", Phase::Rules).writes_entities(),
                    |context| {
                        if context.tick().get() == 1 {
                            context
                                .spawn(&id("test:cow"), pose_at(1.0), ComponentBag::new())
                                .unwrap();
                        }
                    },
                );
            }),
            plugin("test:b", |registrar| {
                registrar.entity_kind(EntityKindSpec::new("test:pig"));
                registrar.system(
                    SystemSpec::new("test:b_s", Phase::Rules)
                        .writes_entities()
                        .after("test:a_s"),
                    |context| {
                        if context.tick().get() == 1 {
                            context
                                .spawn(&id("test:pig"), pose_at(2.0), ComponentBag::new())
                                .unwrap();
                        }
                    },
                );
            }),
        ];
        if reverse {
            plugins.reverse();
        }
        let mut rig = build(move |_, _| plugins).unwrap();
        rig.server.step();
        rig.server
            .world()
            .entities()
            .iter()
            .map(|entity| (entity.id.get(), entity.kind.to_string()))
            .collect::<Vec<_>>()
    };
    let listed = kinds_by_id(false);
    assert_eq!(
        listed,
        [(1, "test:cow".to_owned()), (2, "test:pig".to_owned())]
    );
    assert_eq!(kinds_by_id(true), listed);
}

#[test]
fn a_rule_asks_where_down_is_for_the_voxels_it_looks_at_and_gets_the_answer_in_the_grids_own_axes()
{
    let log = new_log();
    let mut rig = build(|_, _| {
        let system_log = Arc::clone(&log);
        vec![plugin("test:gravity", move |registrar| {
            let log = Arc::clone(&system_log);
            registrar.system(
                SystemSpec::new("test:ask_gravity", Phase::Rules),
                move |context| {
                    if context.tick().get() != 1 {
                        return;
                    }
                    let here = WorldPosition::new(BrickCoordinate::ORIGIN, [4.0, 5.0, 6.0]);
                    // Turned over about the x axis, a ship's down is up.
                    let upside_down = voxel_space::GridPose::new(
                        here,
                        Orientation::from_components([1.0, 0.0, 0.0, 0.0]).unwrap(),
                    );
                    let ship = context
                        .world()
                        .create_grid(voxel_space::LevelIndex::MAIN, upside_down)
                        .unwrap();
                    let show = |gravity: [f64; 3]| {
                        format!(
                            "{:.1} {:.1} {:.1}",
                            gravity[0] + 0.0,
                            gravity[1] + 0.0,
                            gravity[2] + 0.0
                        )
                    };
                    note(
                        &log,
                        format!(
                            "terrain {}",
                            show(context.gravity_at(GridId::MAIN, here).unwrap())
                        ),
                    );
                    note(
                        &log,
                        format!("ship {}", show(context.gravity_at(ship, here).unwrap())),
                    );
                    let missing = GridId::new(GridId::FIRST_ALLOCATED + 99);
                    note(
                        &log,
                        format!("missing {}", context.gravity_at(missing, here).is_err()),
                    );
                },
            );
        })]
    })
    .unwrap();
    rig.server.step();
    assert_eq!(
        lines(&log),
        ["terrain 0.0 -5.0 0.0", "ship 0.0 5.0 0.0", "missing true"]
    );
}

#[test]
fn a_ship_put_into_a_file_is_an_event_once_and_the_handler_finds_it_in_its_file() {
    let log = new_log();
    let mut rig = build(|_, _| {
        let log = Arc::clone(&log);
        vec![plugin("test:p", move |registrar| {
            let heard = Arc::clone(&log);
            registrar.on::<ShipParked>(HandlerSpec::new("test:parked"), move |event, context| {
                let parked = context.world().data().grids().get_parked(event.grid);
                note(
                    &heard,
                    format!(
                        "parked {} in a file {} in memory {}",
                        event.grid.get() - GridId::FIRST_ALLOCATED,
                        parked.is_some(),
                        context.world().data().grids().get(event.grid).is_some()
                    ),
                );
            });
            let acting = Arc::clone(&log);
            registrar.system(
                SystemSpec::new("test:put_away", Phase::Rules),
                move |context| {
                    if context.tick().get() != 1 {
                        return;
                    }
                    let pose = voxel_space::GridPose::identity();
                    let first = context
                        .world()
                        .create_grid(voxel_space::LevelIndex::MAIN, pose)
                        .unwrap();
                    let second = context
                        .world()
                        .create_grid(voxel_space::LevelIndex::MAIN, pose)
                        .unwrap();
                    context.world().park_ship(second, false).unwrap();
                    context.world().park_ship(first, false).unwrap();
                    // Put away already: refused, and no event for it.
                    note(
                        &acting,
                        format!("again {}", context.world().park_ship(first, false).is_err()),
                    );
                },
            );
        })]
    })
    .unwrap();
    rig.server.step();
    rig.server.step();
    assert_eq!(
        lines(&log),
        [
            "again true",
            "parked 1 in a file true in memory false",
            "parked 0 in a file true in memory false",
        ]
    );
}

#[test]
fn work_is_pending_while_any_plugin_says_it_has_some() {
    let game = game();
    let world = sample_world(&game);
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let also = Arc::clone(&busy);
    let host = PluginHost::new(
        vec![
            plugin("test:idle", |registrar| {
                registrar.pending_work(|| false);
            }),
            plugin("test:busy", move |registrar| {
                let busy = Arc::clone(&also);
                registrar.pending_work(move || busy.load(Ordering::SeqCst));
            }),
            plugin("test:no_work", |_| {}),
        ],
        &world,
    )
    .unwrap();
    assert!(!host.work_pending());
    busy.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(host.work_pending());
    busy.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(!host.work_pending());
    // And a host with no plugin that says so has none.
    assert!(!PluginHost::new(Vec::new(), &world).unwrap().work_pending());
}

/// The answers to holes a client asked about, as they came, and the replies that came with them.
fn hole_answers(client: &mut Client) -> (Vec<plugin_host::HoleAnswer>, Vec<String>) {
    let (mut answers, mut replies) = (Vec::new(), Vec::new());
    while let Some(frame) = client.connection.receive().unwrap_or(None) {
        match ServerMessage::decode(&frame) {
            Ok(ServerMessage::CommandReply { text }) => replies.push(text),
            Ok(ServerMessage::GameMessage { kind, payload })
                if kind == plugin_host::HoleAnswer::kind() =>
            {
                answers.push(plugin_host::HoleAnswer::decode(&payload).unwrap());
            }
            _ => {}
        }
    }
    (answers, replies)
}

fn ask_about(client: &mut Client, request: u32, line: &str) {
    client.send(&ClientMessage::GameMessage {
        kind: plugin_host::HoleRequest::kind(),
        payload: plugin_host::HoleRequest {
            request,
            line: line.to_owned(),
        }
        .encode(),
    });
}

#[test]
fn a_hole_the_window_asks_about_is_run_and_answered_with_its_value_or_why_it_failed() {
    let (mut rig, log) = rig_with_values();
    let mut client = rig.join();
    rig.server.step();
    let _ = client.replies();
    ask_about(&mut client, 7, "/chatty");
    ask_about(&mut client, 8, "/pick {/name}");
    ask_about(&mut client, 9, "/broken");
    ask_about(&mut client, 10, "/go {/broken}");
    rig.server.step();
    rig.server.step();
    let (answers, replies) = hole_answers(&mut client);
    let outcomes: Vec<(u32, Result<CommandValue, String>)> = answers
        .into_iter()
        .map(|answer| (answer.request, answer.outcome))
        .collect();
    assert_eq!(
        outcomes,
        [
            (7, Ok(CommandValue::Text("x".to_owned()))),
            (8, Ok(CommandValue::None)),
            (9, Err("it broke".to_owned())),
            (10, Err("hole 1 (at character 5): it broke".to_owned())),
        ]
    );
    // what the commands replied is said as ever; a failure is the window's to say, so the server does not
    assert_eq!(replies, ["hello", "pick Alex"]);
    assert_eq!(lines(&log), ["chatty", "name", "broken", "broken"]);
    assert_eq!(rig.malformed.load(Ordering::Relaxed), 0);
}

#[test]
fn a_value_no_hole_could_take_is_answered_as_a_failure_and_a_bad_request_is_counted() {
    let mut rig = build(|_, _| {
        vec![plugin("test:big", |registrar| {
            registrar.command(
                CommandSpec::new("big", "gives too much").class(CommandClass::Read),
                |context, _, _| context.give(CommandValue::Text("y".repeat(2000))),
            );
        })]
    })
    .unwrap();
    let mut client = rig.join();
    rig.server.step();
    let _ = client.replies();
    ask_about(&mut client, 1, "/big");
    client.send(&ClientMessage::GameMessage {
        kind: plugin_host::HoleRequest::kind(),
        payload: vec![255; 3],
    });
    rig.server.step();
    rig.server.step();
    let (answers, _) = hole_answers(&mut client);
    assert_eq!(answers.len(), 1);
    assert_eq!(
        answers[0].outcome,
        Err("its result is 2000 bytes long and a result may be at most 1024".to_owned())
    );
    assert_eq!(rig.malformed.load(Ordering::Relaxed), 1);
}

// ---- who may use which command (scripting-spec.md 6 and 7) ----

// groups, rules, bans and the questions about them
#[path = "host_parts/rules.rs"]
mod rules;

// code after `>` and in `{>}` holes
#[path = "host_parts/scripts.rs"]
mod scripts;

// commands called from code
#[path = "host_parts/script_commands.rs"]
mod script_commands;

// what scripts read of the game
#[path = "host_parts/script_data.rs"]
mod script_data;

// `help()` in code
#[path = "host_parts/script_saves.rs"]
mod script_saves;

#[path = "host_parts/script_shared.rs"]
mod script_shared;

#[path = "host_parts/script_shared_grants.rs"]
mod script_shared_grants;

#[path = "host_parts/script_shared_saves.rs"]
mod script_shared_saves;

#[path = "host_parts/script_functions.rs"]
mod script_functions;

#[path = "host_parts/script_function_grants.rs"]
mod script_function_grants;

#[path = "host_parts/script_function_marks.rs"]
mod script_function_marks;

// code of several lines, from the script box
#[path = "host_parts/script_boxes.rs"]
mod script_boxes;

#[path = "host_parts/script_function_loans.rs"]
mod script_function_loans;

#[path = "host_parts/script_help.rs"]
mod script_help;

#[path = "host_parts/commands_on_players.rs"]
mod commands_on_players;

#[path = "host_parts/script_screens.rs"]
mod script_screens;

#[path = "host_parts/script_screens_of_others.rs"]
mod script_screens_of_others;

/// What a program that runs a server keeps of one of its lists, and what it is told.
#[derive(Clone, Default)]
struct Kept {
    keys: Arc<Mutex<Vec<Vec<PlayerKey>>>>,
    notes: Log,
    /// Why the list cannot be written, if it cannot.
    failure: Option<&'static str>,
}

impl ListKeeper for Kept {
    fn keep(&mut self, keys: &BTreeSet<PlayerKey>) -> Result<(), String> {
        self.keys
            .lock()
            .unwrap()
            .push(keys.iter().copied().collect());
        self.failure.map_or(Ok(()), |why| Err(why.to_owned()))
    }

    fn note(&mut self, line: &str) {
        note(&self.notes, line.to_owned());
    }
}

fn key_of(ordinal: u8) -> PlayerKey {
    test_identity(ordinal).player_key()
}

fn short_key_of(ordinal: u8) -> String {
    key_of(ordinal).to_string()[..8].to_owned()
}

/// `/build` is for everyone, `/rule tides` for ops (the subcommand says nothing of its own), `/word` replies its words.
fn plugin_with_access() -> Box<dyn Plugin> {
    plugin("test:access", |registrar| {
        registrar.command(
            CommandSpec::new("build", "builds").class(CommandClass::Change),
            |context, client, _| context.reply(client, "built"),
        );
        registrar.command(
            CommandSpec::new("rule", "changes a rule")
                .class(CommandClass::Change)
                .default_access(DefaultAccess::Ops)
                .subcommand(CommandSpec::new("tides", "turns the tides")),
            |context, client, _| context.reply(client, "ruled"),
        );
        registrar.command(
            CommandSpec::new("word", "says its words")
                .class(CommandClass::Read)
                .argument(Argument::rest("words").optional()),
            |context, client, arguments| context.reply(client, &arguments.rest(0).join(" ")),
        );
    })
}

fn rig_with_roots(roots: Roots) -> Rig {
    build_with_roots(|_, _| vec![plugin_with_access()], roots).unwrap()
}

fn say(rig: &mut Rig, client: &mut Client, command: &str) -> Vec<String> {
    client.send(&ClientMessage::Command {
        text: command.to_owned(),
    });
    rig.server.step();
    rig.server.step();
    client.replies()
}

const NOT_FOR_YOU: &str = "you may not use /rule tides: it is for ops";
const CODE: &str = "1a2b-3c4d-5e6f-7081";

#[test]
fn a_command_for_ops_is_refused_with_words_to_a_player_who_is_not_one_and_stops_a_line() {
    // an empty list of roots means nobody
    let mut rig = rig_with_roots(Roots::nobody());
    let mut alex = rig.join();
    let _ = alex.replies();
    assert_eq!(say(&mut rig, &mut alex, "/build"), ["built"]);
    assert_eq!(say(&mut rig, &mut alex, "/rule tides"), [NOT_FOR_YOU]);
    assert_eq!(
        say(&mut rig, &mut alex, "/word {/rule tides} after"),
        [format!("hole 1 (at character 7): {NOT_FOR_YOU}")]
    );
    assert_eq!(
        say(&mut rig, &mut alex, "/perm"),
        ["you may use what everyone may"]
    );
    assert_eq!(
        say(&mut rig, &mut alex, "/perm group add op player"),
        ["you may not use /perm group add: only root may"]
    );
    assert_eq!(
        say(&mut rig, &mut alex, "/perm become_root 1234"),
        ["this server has no setup code to give"]
    );
}

#[test]
fn root_may_use_everything_and_decides_who_is_an_op_and_an_op_may_not_say_who_is() {
    let mut rig = rig_with_roots(Roots::of([key_of(1)]));
    let mut root = rig.join();
    let mut other = rig.join();
    let (_, _) = (root.replies(), other.replies());
    assert_eq!(say(&mut rig, &mut root, "/rule tides"), ["ruled"]);
    assert_eq!(
        say(&mut rig, &mut root, "/perm"),
        ["you are root: you may use everything"]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm group members op"),
        ["there are no ops"]
    );
    // the second player to join is called player_2, and a nickname is looked up without regard to case
    let second = format!("player_2 ({})", short_key_of(2));
    assert_eq!(
        say(&mut rig, &mut root, "/perm group add op PLAYER_2"),
        [format!("{second} is now an op")]
    );
    assert_eq!(other.replies(), ["you are now an op"]);
    assert_eq!(
        say(&mut rig, &mut root, "/perm group add op player_2"),
        [format!("{second} is an op already")]
    );
    assert_eq!(say(&mut rig, &mut other, "/rule tides"), ["ruled"]);
    assert_eq!(say(&mut rig, &mut other, "/perm"), ["you are an op"]);
    assert_eq!(
        say(&mut rig, &mut other, "/perm group remove op player"),
        ["you may not use /perm group remove: only root may"]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm group members op"),
        [format!("the ops: {second}")]
    );
    // by the key, which works for a player who is not here
    let third = key_of(3);
    assert_eq!(
        say(&mut rig, &mut root, &format!("/perm group add op {third}")),
        [format!("{} is now an op", short_key_of(3))]
    );
    // in the order of the keys, one who is not here by the whole key
    let mut members = [(key_of(2), second.clone()), (third, third.to_string())];
    members.sort();
    assert_eq!(
        say(&mut rig, &mut root, "/perm group members op"),
        [format!("the ops: {}, {}", members[0].1, members[1].1)]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm group remove op player_2"),
        [format!("{second} is no longer an op")]
    );
    assert_eq!(other.replies(), ["you are no longer an op"]);
    assert_eq!(say(&mut rig, &mut other, "/rule tides"), [NOT_FOR_YOU]);
    assert_eq!(
        say(&mut rig, &mut root, "/perm group remove op player_2"),
        [format!("{second} is not an op")]
    );
    for (wrong, why) in [
        (
            "/perm group add op nobody_at_all",
            "there is no player nobody_at_all here: name one who is connected, or give their key",
        ),
        (
            "/perm group add wizards player_2",
            "there is no group wizards; there is op",
        ),
        (
            "/perm group add everyone player_2",
            "every player is in everyone: it cannot be changed",
        ),
    ] {
        assert_eq!(say(&mut rig, &mut root, wrong), [why], "{wrong}");
    }
}

#[test]
fn an_in_process_server_makes_every_player_root() {
    let mut rig = rig_with_roots(Roots::everyone());
    let mut anyone = rig.join();
    let _ = anyone.replies();
    assert_eq!(say(&mut rig, &mut anyone, "/rule tides"), ["ruled"]);
    assert_eq!(
        say(&mut rig, &mut anyone, "/perm"),
        ["you are root: you may use everything"]
    );
}

#[test]
fn the_list_of_commands_and_help_show_each_player_what_they_may_use() {
    let mut rig = rig_with_roots(Roots::of([key_of(1)]));
    let mut root = rig.join();
    let mut other = rig.join();
    let (_, _) = (root.replies(), other.replies());
    assert_eq!(
        say(&mut rig, &mut other, "/nonsense"),
        [
            "unknown command; try /build, /help [COMMAND], /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /word [WORDS...]"
        ]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/nonsense"),
        [
            "unknown command; try /build, /help [COMMAND], /perm [group|grant|deny|revoke|ban|unban|why|what|who|rules|log], /rule tides, /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /word [WORDS...]"
        ]
    );
    assert_eq!(say(&mut rig, &mut other, "/help").len(), 6);
    assert_eq!(say(&mut rig, &mut root, "/help").len(), 8);
    assert_eq!(
        say(&mut rig, &mut other, "/help rule"),
        ["you may not use /rule: it is for ops"]
    );
    assert_eq!(say(&mut rig, &mut root, "/help rule").len(), 2);
}

#[test]
fn the_first_player_to_give_the_setup_code_becomes_root_and_wrong_codes_are_counted_and_slowed() {
    let kept = Kept::default();
    let roots = Roots::nobody()
        .with_setup_code(CODE)
        .kept_by(Box::new(kept.clone()));
    let mut rig = rig_with_roots(roots);
    let mut alex = rig.join();
    let mut second = rig.join();
    let (_, _) = (alex.replies(), second.replies());
    assert_eq!(
        say(&mut rig, &mut alex, "/nonsense"),
        [
            "unknown command; try /build, /help [COMMAND], /perm [become_root], /screen dismiss, /shared_function call|grant|revoke|mark|unmark|lend|take_back|list|rules|why|calls, /shared_variable grant|revoke|list|rules|why, /word [WORDS...]"
        ]
    );
    assert_eq!(
        say(&mut rig, &mut alex, "/perm become_root 0000-0000-0000-0000"),
        ["that is not the code"]
    );
    // the next attempt, by anyone, has to wait
    let right = format!("/perm become_root {CODE}");
    assert_eq!(
        say(&mut rig, &mut second, &right),
        ["a wrong code was given a moment ago: wait and try again"]
    );
    for _ in 0..SETUP_CODE_WAIT_TICKS {
        rig.server.step();
    }
    // the case and the dashes do not matter
    assert_eq!(
        say(&mut rig, &mut alex, "/perm become_root 1A2B3C4D5E6F7081"),
        ["you are root now: you may use everything"]
    );
    assert_eq!(say(&mut rig, &mut alex, "/rule tides"), ["ruled"]);
    assert_eq!(*kept.keys.lock().unwrap(), [vec![key_of(1)]]);
    assert_eq!(
        say(&mut rig, &mut second, &right),
        ["this server has no setup code to give"]
    );
    let notes = lines(&kept.notes);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(
        notes[0].starts_with("a wrong setup code from player ("),
        "{notes:?}"
    );
    assert!(notes[1].ends_with(") is root now"), "{notes:?}");
    assert!(
        notes.iter().all(|line| !line.contains("1a2b")),
        "the code is not written down: {notes:?}"
    );
}

#[test]
fn a_server_that_has_a_root_already_takes_no_setup_code() {
    let mut rig = rig_with_roots(Roots::of([key_of(9)]).with_setup_code(CODE));
    let mut alex = rig.join();
    let _ = alex.replies();
    assert_eq!(
        say(&mut rig, &mut alex, &format!("/perm become_root {CODE}")),
        ["this server has no setup code to give"]
    );
}

#[test]
fn the_console_is_root_and_runs_what_needs_no_player() {
    let mut rig = rig_with_roots(Roots::nobody());
    let mut alex = rig.join();
    let _ = alex.replies();
    assert_eq!(
        rig.server.run_console_command("perm group add op player"),
        [format!("player ({}) is now an op", short_key_of(1))]
    );
    rig.server.step();
    assert_eq!(alex.replies(), ["you are now an op"]);
    assert_eq!(say(&mut rig, &mut alex, "/rule tides"), ["ruled"]);
    assert_eq!(
        rig.server.run_console_command("/perm"),
        ["you are the console: you may use everything"]
    );
    assert_eq!(
        rig.server.run_console_command("/build"),
        ["/build needs a player: the console is not one"]
    );
    assert_eq!(rig.server.run_console_command("/help").len(), 8);
}

#[test]
fn the_ops_are_those_the_server_is_told_of_and_each_change_is_handed_back_to_be_kept() {
    let kept = Kept::default();
    let mut rig = build_with_lists(
        sample_world(&game()),
        |_, _| vec![plugin_with_access()],
        Roots::of([key_of(1)]),
        Ops::of([key_of(2)]).kept_by(Box::new(kept.clone())),
    )
    .unwrap();
    let mut root = rig.join();
    let mut other = rig.join();
    let (_, _) = (root.replies(), other.replies());
    assert_eq!(say(&mut rig, &mut other, "/rule tides"), ["ruled"]);
    assert!(
        kept.keys.lock().unwrap().is_empty(),
        "nothing has changed yet"
    );
    let third = key_of(3);
    say(&mut rig, &mut root, &format!("/perm group add op {third}"));
    say(&mut rig, &mut root, "/perm group remove op player_2");
    assert_eq!(
        say(&mut rig, &mut other, "/rule tides"),
        ["you are no longer an op", NOT_FOR_YOU]
    );
    say(
        &mut rig,
        &mut root,
        &format!("/perm group remove op {third}"),
    );
    // what changes nothing is not written again
    say(&mut rig, &mut root, "/perm group remove op player_2");
    let mut both = vec![key_of(2), third];
    both.sort();
    assert_eq!(*kept.keys.lock().unwrap(), [both, vec![third], vec![]]);
    assert!(
        rig.save_sections()
            .iter()
            .all(|section| section.identifier != id("engine:permissions")),
        "the world holds nothing about them"
    );
}

#[test]
fn a_world_brings_no_ops_with_it_and_what_one_was_once_given_is_left_as_it_is() {
    // what the first build of ops wrote into a world: one group, "op", of one key (the second player's)
    let mut payload = vec![1, 2, b'o', b'p', 1];
    payload.extend_from_slice(key_of(2).bytes());
    let old = Section {
        identifier: id("engine:permissions"),
        version: 1,
        payload,
    };
    let mut world = sample_world(&game());
    world.set_opaque_section(old.clone());
    let mut rig = build_in(
        world,
        |_, _| vec![plugin_with_access()],
        Roots::of([key_of(1)]),
    )
    .unwrap();
    let mut root = rig.join();
    let mut other = rig.join();
    let (_, _) = (root.replies(), other.replies());
    assert_eq!(say(&mut rig, &mut other, "/rule tides"), [NOT_FOR_YOU]);
    assert_eq!(
        say(&mut rig, &mut root, "/perm group members op"),
        ["there are no ops"]
    );
    say(&mut rig, &mut root, "/perm group add op player_2");
    // nothing reads or writes it any more, so it is kept like any data nobody knows
    assert!(rig.save_sections().contains(&old));
}

#[test]
fn an_op_whose_list_cannot_be_written_is_one_until_the_server_stops_and_that_is_said() {
    let kept = Kept {
        failure: Some("the disk is full"),
        ..Kept::default()
    };
    let mut rig = build_with_lists(
        sample_world(&game()),
        |_, _| vec![plugin_with_access()],
        Roots::of([key_of(1)]),
        Ops::none().kept_by(Box::new(kept.clone())),
    )
    .unwrap();
    let mut root = rig.join();
    let mut other = rig.join();
    let (_, _) = (root.replies(), other.replies());
    assert_eq!(
        say(&mut rig, &mut root, "/perm group add op player_2"),
        [format!(
            "player_2 ({}) is now an op until the server stops, but the list of ops could not be written: the disk is full",
            short_key_of(2)
        )]
    );
    assert_eq!(other.replies(), ["you are now an op"]);
    assert_eq!(say(&mut rig, &mut other, "/rule tides"), ["ruled"]);
    assert_eq!(
        lines(&kept.notes),
        ["the list of ops could not be written: the disk is full"]
    );
}

#[test]
fn help_of_a_command_that_is_only_partly_for_a_player_says_only_that_part() {
    // a command whose subcommands are all for ops, though it says nothing of itself
    let part = || {
        plugin("test:part", |registrar| {
            registrar.command(
                CommandSpec::new("tide", "moves the sea")
                    .class(CommandClass::Change)
                    .subcommand(
                        CommandSpec::new("turn", "turns it").default_access(DefaultAccess::Ops),
                    ),
                |_, _, _| {},
            );
        })
    };
    let mut rig = build(|_, _| vec![part()]).unwrap();
    let mut player = rig.join();
    let _ = player.replies();
    assert_eq!(
        say(&mut rig, &mut player, "/help perm"),
        ["/perm: says what you may use"],
        "nothing about groups, or about a code there is none of"
    );
    assert_eq!(
        say(&mut rig, &mut player, "/help tide"),
        ["you may not use any of /tide"]
    );
    let mut with_a_code =
        build_with_roots(|_, _| vec![part()], Roots::nobody().with_setup_code(CODE)).unwrap();
    let mut player = with_a_code.join();
    let _ = player.replies();
    let lines = say(&mut with_a_code, &mut player, "/help perm");
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[1].starts_with("/perm become_root CODE: "),
        "{lines:?}"
    );
}
