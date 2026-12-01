//! Throwaway probe for the scripting data review: how do host objects behave in the fork, as far as names depend on it?
//! A stand-in host serves `server.players.by_nickname(NAME)`; each case is a snippet fed to a session.

use std::time::Instant;

use monty::{Dump, MontyRepl, ReplProgress, Session, SessionRef, dump};
use monty_types::{
    CompileOptions, ExcType, MontyException, MontyObject, MontyUuid, NameLookupResult, PrintWriter, ResourceTracker,
};

const SERVER_CLASS: u128 = 1;
const PLAYERS_CLASS: u128 = 2;
const PLAYER_CLASS: u128 = 3;
const SERVER: u128 = 10;
const PLAYERS: u128 = 11;

/// What the host knows; `asked` counts what the sandbox came to it for.
struct Host {
    /// Whether a player object carries its key up front (an eager attribute).
    eager_key: bool,
    gone: bool,
    asked: Vec<String>,
}

fn uuid(value: u128) -> MontyUuid {
    MontyUuid::from_u128(value)
}

impl Host {
    fn object(&self, class: &str, class_id: u128, id: u128, attributes: Vec<(&str, MontyObject)>) -> MontyObject {
        let class_type = MontyObject::class_type(class, uuid(class_id), true, false, []);
        MontyObject::class_instance(
            class_type,
            uuid(id),
            attributes
                .into_iter()
                .map(|(name, value)| (MontyObject::string(name), value)),
        )
    }

    /// The player of a number: the id of the object is made from it, as it would be from a key.
    fn player(&self, number: u128) -> MontyObject {
        let eager = if self.eager_key {
            vec![("key", MontyObject::string(format!("key{number}")))]
        } else {
            Vec::new()
        };
        self.object("Player", PLAYER_CLASS, 100 + number, eager)
    }

    fn attribute(&mut self, object: MontyUuid, name: &str) -> NameLookupResult {
        self.asked.push(name.to_owned());
        if object == uuid(SERVER) && name == "players" {
            return NameLookupResult::Value(self.object("Players", PLAYERS_CLASS, PLAYERS, Vec::new()));
        }
        if self.gone {
            return NameLookupResult::Error(MontyException::new(
                ExcType::RuntimeError,
                Some("that player is not here".to_owned()),
            ));
        }
        match name {
            "position" => NameLookupResult::Value(MontyObject::named_tuple(
                "Position",
                ["x", "y", "z"],
                [MontyObject::float(1.5), MontyObject::float(64.0), MontyObject::float(-3.0)],
            )),
            "z" => NameLookupResult::Value(MontyObject::float(-3.0)),
            "nickname" => NameLookupResult::Value(MontyObject::string("Alex")),
            _ => NameLookupResult::Undefined,
        }
    }

    fn method(&mut self, name: &str) -> MontyObject {
        self.asked.push(format!("{name}()"));
        match name {
            "by_nickname" => self.player(1),
            "other" => self.player(2),
            "all" => MontyObject::list([self.player(1), self.player(2)]),
            _ => MontyObject::none(),
        }
    }
}

fn last_line(error: &MontyException) -> String {
    let text = error.to_string();
    text.lines().last().unwrap_or("").chars().take(170).collect()
}

/// Feeds one snippet, answering the host's questions; gives the session back with the repr of the value, or the error.
fn feed(repl: MontyRepl, host: &mut Host, code: &str) -> (MontyRepl, String) {
    let mut printed = String::new();
    let mut progress = match repl.feed_start(code, vec![], PrintWriter::CollectString(&mut printed, Some(1 << 16))) {
        Ok(progress) => progress,
        Err(failed) => {
            let text = format!("ERROR {}", last_line(&failed.error));
            return (failed.repl, text);
        }
    };
    loop {
        let print = PrintWriter::CollectString(&mut printed, Some(1 << 16));
        let next = match progress {
            ReplProgress::NameLookup(lookup) => {
                let answer = match lookup.object_id() {
                    Some(object) => host.attribute(object, &lookup.name),
                    None if lookup.name == "server" => {
                        NameLookupResult::Value(host.object("Server", SERVER_CLASS, SERVER, Vec::new()))
                    }
                    None => NameLookupResult::Undefined,
                };
                lookup.resume(answer, print)
            }
            ReplProgress::FunctionCall(call) => {
                let answer = host.method(&call.function_name);
                call.resume(answer, print)
            }
            ReplProgress::Complete { repl, value } => {
                let shown = if printed.is_empty() {
                    value.py_repr()
                } else {
                    format!("{}   [printed {printed:?}]", value.py_repr())
                };
                return (repl, shown);
            }
            _ => panic!("a pause the probe does not serve"),
        };
        progress = match next {
            Ok(progress) => progress,
            Err(failed) => {
                let text = format!("ERROR {}", last_line(&failed.error));
                return (failed.repl, text);
            }
        };
    }
}

fn session() -> MontyRepl {
    MontyRepl::new("probe.py", ResourceTracker::default(), CompileOptions::default())
}

fn main() {
    let setup = "alex = server.players.by_nickname('Alex')";
    let cases: &[(&str, &str)] = &[
        ("the model line", "server.players.by_nickname('Alex').position.z + 5"),
        ("repr of a player", "alex"),
        ("repr of server", "server"),
        ("type name", "type(alex).__name__"),
        ("unknown attribute", "alex.health"),
        ("position: fields, index, unpacking", "p = alex.position\nx, y, z = p\n(p, p.z, p[2], x)"),
        ("position + tuple", "alex.position + (0, 0, 5)"),
        ("position - position", "alex.position - alex.position"),
        ("assign an attribute, read it back", "alex.z = 100\nalex.z"),
        ("the same through a fresh object", "server.players.by_nickname('Alex').z"),
        ("assign a made-up attribute", "alex.helth = 20\nalex.helth"),
        ("same player twice ==", "server.players.by_nickname('Alex') == server.players.by_nickname('Alex')"),
        ("two different players ==", "server.players.by_nickname('Alex') == server.players.other()"),
        ("a player as a dict key", "{alex: 1}"),
        ("a player in a set", "{alex}"),
        ("player in a list", "server.players.by_nickname('Alex') in server.players.all()"),
        ("iterate server.players", "[p for p in server.players]"),
        ("len(server.players)", "len(server.players)"),
        ("server.players['Alex']", "server.players['Alex']"),
        ("iterate a method's list", "[p for p in server.players.all()]"),
        ("dir()", "dir(alex)"),
        ("underscore name", "alex._secret"),
        ("if of a player", "bool(alex)"),
        ("vars/asdict", "alex.__dict__"),
    ];
    for eager_key in [false, true] {
        println!("==== player objects {} an eager key", if eager_key { "with" } else { "without" });
        for (label, code) in cases {
            let mut host = Host { eager_key, gone: false, asked: Vec::new() };
            let (repl, shown) = feed(session(), &mut host, setup);
            assert!(!shown.starts_with("ERROR"), "{shown}");
            host.asked.clear();
            let (_, shown) = feed(repl, &mut host, code);
            println!("{label:36} => {shown}\n{:36}    host asked: {:?}", "", host.asked);
        }
    }

    println!("==== kept across feeds, then gone, then dumped and loaded");
    let mut host = Host { eager_key: true, gone: false, asked: Vec::new() };
    let (repl, _) = feed(session(), &mut host, setup);
    host.gone = true;
    let (repl, shown) = feed(repl, &mut host, "alex.position");
    println!("read after the player left           => {shown}");
    let (repl, shown) = feed(repl, &mut host, "alex");
    println!("repr after the player left           => {shown}");
    let bytes = dump("probe.py", None, &[], SessionRef::Idle(&repl)).expect("dumps");
    let Session::Idle(restored) = Dump::load(&bytes).expect("loads").state else {
        panic!("an idle session");
    };
    let mut fresh = Host { eager_key: true, gone: false, asked: Vec::new() };
    let (_, shown) = feed(*restored, &mut fresh, "(alex, alex.position.z, server.players.by_nickname('Alex') == alex)");
    println!("after dump and load, a new host      => {shown}");
    println!("                                        host asked: {:?}   dump: {} bytes", fresh.asked, bytes.len());

    println!("==== cost (release build)");
    for (label, code) in [
        ("1000 reads of a lazy attribute", "t = 0\nfor i in range(1000):\n    t += alex.z\nt"),
        ("1000 reads of an eager attribute", "t = 0\nfor i in range(1000):\n    t += len(alex.key)\nt"),
    ] {
        let mut host = Host { eager_key: true, gone: false, asked: Vec::new() };
        let (repl, _) = feed(session(), &mut host, setup);
        let started = Instant::now();
        let (_, shown) = feed(repl, &mut host, code);
        println!("{label:36} => {shown} in {:?}", started.elapsed());
    }
}
