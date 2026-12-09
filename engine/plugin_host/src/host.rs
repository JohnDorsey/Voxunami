use std::any::TypeId;
use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use line_language::{Call, CommandValue, Runner as HoleRunner, Sigil};
use namespaced_id::NamespacedId;
use protocol::{ClientId, Message, PlayerKey, Tick};
use script_host::{
    ErrorKind, KeptSession, KeptValue, ObjectId, ScriptCall, ScriptError, ScriptValue, ScriptWorld,
};
use server::{Audience, GameLogic, ServerWorld};
use voxel_grid::ChannelIndex;
use voxel_space::{GridId, VoxelCoordinate};
use world_storage::far_nodes::FarFileName;
use world_storage::{FarFileMaker, SavedShip, Section, ShipFormat, WorldData};

use entities::EntityCatalog;

use crate::command::{
    Argument, Asked, CommandClass, CommandNode, CommandSpec, OTHERS, split_the_player,
};
use crate::context::{
    CommandOutcome, Context, Intent, MindContext, Queue, Queued, send_screen_closed,
};
use crate::error::RegistrationError;
use crate::event::{
    ChannelsChanged, PlayerJoined, PlayerLeft, PromptAnswered, ShipParked, UiResponded,
};
use crate::forms::{FormOwner, UiAction, UiResponse};
use crate::hole::{HoleAnswer, HoleRequest};
use crate::perm_command::{self, PERM_COMMAND};
use crate::perm_queries::{A_BAN_WINS, A_DENY_GOES_DOWN, NARROWER_WINS};
use crate::perm_words;
use crate::permission::{Actor, Ops, Permissions, Refusal, Roots, Rules};
use crate::prompt::{PromptAnswer, PromptClosed};
use crate::registrar::{Builder, Plugin, Registrar, finish, registration_order};
use crate::registry::{HandlerKind, Registry, Runner};
use crate::rules::Target;
use crate::script_data::{ScriptAttribute, Thing};
use crate::script_functions;
use crate::script_screens;
use crate::script_sharing;
use crate::scripts::{self, Owner, ServerView, Unread};
use crate::shared_command::{self, FUNCTION_COMMAND, SHARED_COMMAND};
use crate::shared_store::{Refused, Verb};
use crate::spec::Phase;

/// The most events delivered in one tick. A plugin whose handlers send events that make the same
/// handlers send more has a loop; delivery stops for the rest of that tick, and it is counted (see
/// [`PluginHost::cascade_overflows`]). It is deterministic: the same loop stops at the same event.
pub const CASCADE_LIMIT: usize = 4096;

/// Runs a game's plugins as the server's [`GameLogic`].
///
/// A tick, after the engine has taken in the clients' messages, runs the phases in order and the
/// systems of each in the order the plugins gave. **Events** are delivered synchronously: when a
/// system, a handler, a message handler or a command handler returns, the events it sent and one
/// `ChannelsChanged` for each channel it wrote that someone asked about are put in a first-in
/// first-out queue and delivered, each to all its handlers in their order, until none are left. What a
/// handler sends or writes joins the back of the queue (after the other events waiting), so it is
/// delivered once every handler of the event being delivered has run.
pub struct PluginHost {
    registry: Registry,
    queue: Queue,
    tick: Tick,
    prepared: bool,
}

impl fmt::Debug for PluginHost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PluginHost")
            .field("systems", &self.registry.systems.len())
            .field("commands", &self.registry.commands.len())
            .finish_non_exhaustive()
    }
}

impl PluginHost {
    /// Registers the plugins, in dependency order and otherwise by identifier (the order of `plugins`
    /// does not matter), and checks and orders what they registered. `world` is the world the server
    /// starts from.
    pub fn new(
        plugins: Vec<Box<dyn Plugin>>,
        world: &WorldData,
    ) -> Result<Self, RegistrationError> {
        let sequence = registration_order(&plugins)?;
        let mut builder = Builder::default();
        builder.define_engine_events();
        builder.define_engine_script_attributes();
        for index in sequence {
            let plugin = &plugins[index];
            let mut registrar = Registrar::new(plugin.id(), world, &mut builder);
            plugin.register(&mut registrar);
        }
        let registry = finish(builder)?;
        let mut queue = Queue::default();
        queue
            .scripts
            .set_prelude(scripts::prelude(&all_nodes(&registry)));
        queue.scripts.load(world.opaque_sections());
        Ok(Self {
            registry,
            queue,
            tick: Tick::ZERO,
            prepared: false,
        })
    }

    /// The same, with these roots. Without them nobody is root.
    pub fn with_roots(mut self, roots: Roots) -> Self {
        self.queue.permissions.set_roots(roots);
        self
    }

    /// The same, with these ops. Without them nobody is an op.
    pub fn with_ops(mut self, ops: Ops) -> Self {
        self.queue.permissions.set_ops(ops);
        self
    }

    /// The same, with these rules and the marks and loans of shared functions that come with them. Without them there are
    /// none, and what is changed lasts as long as the server. What was given to a function the world does not have as it
    /// was then is dropped, and so is a loan of a variable it does not have.
    pub fn with_rules(mut self, rules: Rules) -> Self {
        self.queue.permissions.set_rules(rules);
        // (a world whose functions or variables cannot be read says nothing of which are there: what is written stays)
        let (functions, variables) = (&self.queue.scripts.functions, &self.queue.scripts.shared);
        if functions.usable().is_ok() && variables.usable().is_ok() {
            self.queue.permissions.drop_function_powers(
                |name, powers| {
                    functions.get(name).is_ok_and(|item| {
                        item.owner == powers.owner && item.payload.0 == powers.source
                    })
                },
                |variable, serial| variables.the_one(variable, serial).is_ok(),
            );
        }
        self
    }

    /// The same, saying how many ticks the server makes a second, which the times of rules are counted in. Without it, 20.
    /// The screen files that scripts may show by name.
    pub fn with_screen_files(mut self, files: crate::script_screens::ScreenFiles) -> Self {
        self.queue.screen_files = files;
        self
    }

    pub fn with_ticks_per_second(mut self, ticks_per_second: u32) -> Self {
        self.queue
            .permissions
            .set_ticks_per_second(ticks_per_second);
        self
    }

    /// The same, with the secret that the random numbers of scripts come from, which the server keeps and tells nobody. Without it
    /// one is made at random when the first script draws, and lasts until the server stops.
    pub fn with_script_secret(mut self, secret: [u8; 32]) -> Self {
        self.queue.scripts.set_secret(secret);
        self
    }

    /// How many ticks delivered more than [`CASCADE_LIMIT`] events.
    pub fn cascade_overflows(&self) -> u32 {
        self.queue.overflows
    }

    /// Tests the codec of every declared message kind on its samples
    /// ([`protocol::check_message`]); the errors say which kind failed and how.
    pub fn check_messages(&self) -> Result<(), Vec<String>> {
        let errors: Vec<String> = self
            .registry
            .messages
            .values()
            .filter_map(|entry| (entry.check)().err())
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// How many payloads of kinds the plugins handle did not decode, and were ignored.
    pub fn malformed_messages(&self) -> u64 {
        self.registry.malformed_messages.load(Ordering::Relaxed)
    }

    /// The count of [`malformed_messages`](Self::malformed_messages) as a handle that outlives the
    /// host's move into the server, for whatever reports on it.
    pub fn malformed_messages_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.registry.malformed_messages)
    }

    /// The kinds of every declared message, in order.
    pub fn declared_messages(&self) -> Vec<NamespacedId> {
        self.registry.messages.keys().cloned().collect()
    }

    /// The usage of every command, by name, as one who may use everything sees them; `/help` is among them when there are any
    /// others.
    pub fn command_usages(&self) -> Vec<String> {
        command_list(&self.registry)
            .iter()
            .map(|spec| spec.listing())
            .collect()
    }

    /// What scripts can read of the game, as the engine and the plugins declared it, by kind of thing and name.
    pub fn script_attributes(&self) -> Vec<ScriptAttribute> {
        self.registry
            .script_attributes
            .values()
            .map(|(attribute, _)| *attribute)
            .collect()
    }

    /// Every command and subcommand the server has, with the id it has in permissions and the class it was declared with,
    /// in order of command name (the host's own `/help` among them).
    pub fn command_nodes(&self) -> Vec<CommandNode> {
        all_nodes(&self.registry)
    }

    /// The scope of each piece of saved plugin state, in the order the sections are written.
    pub fn saved_state_scopes(&self) -> Vec<crate::spec::SaveScope> {
        self.registry
            .saves
            .iter()
            .map(|entry| entry.scope)
            .collect()
    }

    fn prepare(&mut self, world: &mut ServerWorld) {
        if !self.prepared {
            world.watch_channels(self.registry.watched.clone());
            self.prepared = true;
        }
    }
}

/// Turns what was written to watched channels into events, one for each grid and channel, in the
/// order they first appear, and then the ships that were put into files into events, in the order they were.
fn collect_changes(queue: &mut Queue, world: &mut ServerWorld) {
    let parked = world.take_parked_ships();
    let changes = world.take_changes();
    if queue.halted {
        return;
    }
    let mut groups: Vec<(GridId, ChannelIndex, Vec<VoxelCoordinate>)> = Vec::new();
    for change in changes {
        match groups
            .iter_mut()
            .find(|group| group.0 == change.grid && group.1 == change.channel)
        {
            Some(group) => group.2.push(change.voxel),
            None => groups.push((change.grid, change.channel, vec![change.voxel])),
        }
    }
    for (grid, channel, voxels) in groups {
        queue.events.push_back(Queued {
            type_id: TypeId::of::<ChannelsChanged>(),
            payload: Box::new(ChannelsChanged {
                grid,
                channel,
                voxels,
            }),
        });
    }
    // (After the changes: a ship that came into memory and was put away again before they were taken has none, and its handlers find it in its file.)
    for grid in parked {
        queue.events.push_back(Queued {
            type_id: TypeId::of::<ShipParked>(),
            payload: Box::new(ShipParked { grid }),
        });
    }
}

/// Delivers every event waiting, and those that delivering them causes.
fn drain(registry: &Registry, queue: &mut Queue, world: &mut ServerWorld, tick: Tick) {
    loop {
        collect_changes(queue, world);
        let Some(event) = queue.events.pop_front() else {
            return;
        };
        if queue.halted {
            queue.events.clear();
            return;
        }
        queue.delivered += 1;
        if queue.delivered > CASCADE_LIMIT {
            queue.halted = true;
            queue.overflows += 1;
            queue.events.clear();
            let _ = world.take_changes();
            return;
        }
        if let Some(handlers) = registry.handlers.get(&(event.type_id, HandlerKind::Notify)) {
            for handler in handlers {
                {
                    let mut run = handler
                        .run
                        .try_borrow_mut()
                        .expect("an event reached a handler that was still running");
                    let mut context = Context {
                        world: &mut *world,
                        registry,
                        queue: &mut *queue,
                        tick,
                        client: None,
                        declared: None,
                        outcome: CommandOutcome::default(),
                    };
                    run(&*event.payload, &mut context);
                }
                collect_changes(queue, world);
            }
        }
    }
}

/// Runs the commands of a line a player typed, and its `{/}` holes, which are commands too. What the window runs (`{.}` holes)
/// has run before the line was sent; code (`>` and `{>}`) runs on the server, in the owner's session.
struct CommandRunner<'host> {
    registry: &'host Registry,
    queue: &'host mut Queue,
    world: &'host mut ServerWorld,
    tick: Tick,
    caller: Caller<'host>,
    /// What the last code that ran gave, as Python shows it, unless it gave nothing.
    shown: Option<String>,
    /// Whether the whole line is code (`>`); otherwise code runs in a hole, and what it gives fills the hole.
    line_is_code: bool,
    /// What the line has used of what is bounded for a line.
    spent: Spent,
}

/// Who runs a line.
struct Caller<'host> {
    actor: Actor,
    /// Absent for the console, which has no player.
    client: Option<ClientId>,
    /// What the console is told: a client is told over the network.
    console: &'host mut Vec<String>,
    /// The shared functions that are running for them, the outermost first. What is asked of the rules while one runs is
    /// asked of it: see [`Caller::check`].
    acting: Vec<Acting>,
}

impl Caller<'_> {
    fn tell(&mut self, world: &mut ServerWorld, text: &str) {
        match self.client {
            Some(client) => world.reply(client, text),
            None => self.console.push(text.to_owned()),
        }
    }

    /// A command was run on another player. What it said to them is theirs, since it is written to the one it is about;
    /// the caller hears it too, after the other's name, and the other hears whose doing it was.
    fn did_to_another(
        &mut self,
        world: &mut ServerWorld,
        other: ClientId,
        mark: usize,
        typed: &str,
        outcome: CommandOutcome,
    ) -> Result<CommandValue, Fault> {
        let them = world
            .nickname(other)
            .map_or_else(|| "that player".to_owned(), |name| name.as_str().to_owned());
        if let Some(message) = outcome.failure {
            return Err(Fault::from(format!("{them}: {message}")));
        }
        let heard: Vec<String> = world
            .replies_since(mark, other)
            .map(|text| format!("{them}: {text}"))
            .collect();
        let who = match &self.actor {
            Actor::Console => "the console".to_owned(),
            Actor::Player { nickname, .. } => nickname.as_str().to_owned(),
        };
        world.reply(other, &format!("that was {who}, with {typed}"));
        // (what a button does to the one who pressed it is not told to its owner at every press)
        if self.pressed().is_none() {
            for line in heard {
                self.tell(world, &line);
            }
        }
        Ok(outcome.given.unwrap_or(CommandValue::None))
    }

    /// The press of a button that the code that runs came of, if it did.
    fn pressed(&self) -> Option<&Press> {
        self.acting.first().and_then(Acting::press)
    }

    /// Refuses what is not for the caller, or, while a shared function runs for them, what is not for it. The error is
    /// why; [`refusal`] puts it into words for them.
    fn check(&self, permissions: &Permissions, asked: &Asked, now: u64) -> Result<(), String> {
        if let Some(function) = self.acting.last()
            && let Some(answer) = function.check(permissions, &self.actor, asked, now)
        {
            return answer;
        }
        let decision = permissions.decide(&self.actor, asked, now);
        if decision.allowed {
            Ok(())
        } else {
            Err(decision.reason_for_the_refused())
        }
    }

    /// Refuses with words, and remembers that a player was refused (`/perm why PLAYER`).
    fn check_and_remember(
        &self,
        permissions: &mut Permissions,
        asked: &Asked,
        typed: &str,
        now: u64,
    ) -> Result<(), String> {
        self.check(permissions, asked, now).map_err(|reason| {
            if let Actor::Player { key, .. } = &self.actor {
                permissions.refused(Refusal {
                    key: *key,
                    when: now,
                    typed: typed.to_owned(),
                    reason: reason.clone(),
                });
            }
            refusal(typed, &reason)
        })
    }
}

fn refusal(typed: &str, reason: &str) -> String {
    format!("you may not use {typed}: {reason}")
}

/// The connected player a command names, by nickname or by key.
fn player_here(world: &ServerWorld, typed: &str) -> Result<ClientId, Fault> {
    let (_, client) = perm_words::find_player(world, typed).map_err(Fault::bad_arguments)?;
    client.ok_or_else(|| {
        Fault::bad_arguments(format!(
            "there is no player {typed} here: name one who is connected, or give their key"
        ))
    })
}

/// A command as typed down to the subcommand reached.
fn typed(spec: &CommandSpec, subcommand: &[&str]) -> String {
    let mut typed = format!("/{}", spec.name());
    for word in subcommand {
        typed.push(' ');
        typed.push_str(word);
    }
    typed
}

impl CommandRunner<'_> {
    /// Runs one command of the server: checks that the caller may, hands it to its plugin, and delivers what it sent.
    fn perform(&mut self, call: &Call) -> Result<CommandValue, Fault> {
        if call.name == FUNCTION_COMMAND && !self.registry.commands.is_empty() {
            return self.shared_function_command(call);
        }
        let Self {
            registry,
            queue,
            world,
            tick,
            caller,
            ..
        } = self;
        let (registry, tick) = (*registry, *tick);
        let now = world.world_tick();
        if call.name == HELP_COMMAND && !registry.commands.is_empty() {
            let words: Vec<&str> = call
                .items
                .iter()
                .flat_map(|item| item.text.split_whitespace())
                .collect();
            for reply in help(registry, &queue.permissions, caller, &words, now)? {
                caller.tell(world, &reply);
            }
            return Ok(CommandValue::None);
        }
        if call.name == PERM_COMMAND && !registry.commands.is_empty() {
            let spec = perm_command::spec(true);
            let arguments = spec
                .parse_items(&call.items)
                .map_err(Fault::bad_arguments)?;
            let subcommand = arguments.subcommand();
            let asked = spec.asked(HELP_PACK, subcommand);
            let permissions = &mut queue.permissions;
            caller
                .check_and_remember(permissions, &asked, &typed(&spec, subcommand), now)
                .map_err(Fault::not_permitted)?;
            let nodes = all_nodes(registry);
            for reply in perm_command::run(permissions, &caller.actor, &arguments, &nodes, world)? {
                caller.tell(world, &reply);
            }
            return Ok(CommandValue::None);
        }
        if call.name == SHARED_COMMAND && !registry.commands.is_empty() {
            let spec = shared_command::spec();
            let arguments = spec
                .parse_items(&call.items)
                .map_err(Fault::bad_arguments)?;
            let subcommand = arguments.subcommand();
            let asked = spec.asked(HELP_PACK, subcommand);
            caller
                .check_and_remember(
                    &mut queue.permissions,
                    &asked,
                    &typed(&spec, subcommand),
                    now,
                )
                .map_err(Fault::not_permitted)?;
            let mut replies = shared_command::run(
                &mut queue.scripts.shared,
                &queue.permissions,
                &caller.actor,
                &arguments,
                world,
            )?;
            if subcommand == ["rules"] {
                replies.extend(shared_command::loans_of_variable(
                    &queue.scripts.functions,
                    &queue.scripts.shared,
                    &queue.permissions,
                    arguments.word(0),
                    now,
                ));
            }
            for reply in replies {
                caller.tell(world, &reply);
            }
            return Ok(CommandValue::None);
        }
        if call.name == SCREEN_COMMAND && !registry.commands.is_empty() {
            let spec = screen_spec();
            let arguments = spec
                .parse_items(&call.items)
                .map_err(Fault::bad_arguments)?;
            let subcommand = arguments.subcommand();
            let asked = spec.asked(HELP_PACK, subcommand);
            caller
                .check_and_remember(
                    &mut queue.permissions,
                    &asked,
                    &typed(&spec, subcommand),
                    now,
                )
                .map_err(Fault::not_permitted)?;
            let (Some(client), Actor::Player { key, .. }) = (caller.client, &caller.actor) else {
                return Err(Fault::needs_player(
                    "/screen dismiss needs a player: the console is not one".to_owned(),
                ));
            };
            let viewer = Owner::Player(*key);
            let closed = queue.forms.close_all(|to, _, open| {
                to == client && matches!(open.owner, FormOwner::Script(owner) if owner != viewer)
            });
            for (client, id) in &closed {
                send_screen_closed(world, *client, *id);
            }
            let said = match closed.len() {
                0 => "no screen of another player is up".to_owned(),
                1 => "took down 1 screen of another player".to_owned(),
                count => format!("took down {count} screens of other players"),
            };
            caller.tell(world, &said);
            return Ok(CommandValue::None);
        }
        let Some(entry) = registry.commands.get(call.name.as_str()) else {
            let usages: Vec<String> = commands_seen_by(registry, &queue.permissions, caller, now)
                .iter()
                .map(|spec| spec.listing())
                .collect();
            return Err(Fault::no_such_command(if usages.is_empty() {
                "this game has no commands".to_owned()
            } else {
                format!("unknown command; try {}", usages.join(", "))
            }));
        };
        // the words that say which player the command is about, for a command that can be told
        let (items, named) = if entry.spec.names_a_player_anywhere() {
            let (items, named) = split_the_player(&call.items);
            (Cow::Owned(items), named)
        } else {
            (Cow::Borrowed(&call.items[..]), Vec::new())
        };
        let arguments = entry
            .spec
            .parse_items(&items)
            .map_err(Fault::bad_arguments)?;
        let subcommand = arguments.subcommand();
        let asked = typed(&entry.spec, subcommand);
        if let [_, _, ..] = named.as_slice() {
            return Err(Fault::bad_arguments(format!(
                "usage: {}; PLAYER is given twice",
                arguments.usage()
            )));
        }
        if !named.is_empty() && !entry.spec.names_a_player_at(subcommand) {
            return Err(Fault::bad_arguments(format!(
                "usage: {}; there is no argument PLAYER",
                arguments.usage()
            )));
        }
        let node = entry.spec.asked(&entry.pack, subcommand);
        caller
            .check_and_remember(&mut queue.permissions, &node, &asked, now)
            .map_err(Fault::not_permitted)?;
        // whom it is about, when that is somebody other than the one who runs it
        let mut other = None;
        if let Some(name) = named.first() {
            let client = player_here(world, name)?;
            if Some(client) != caller.client {
                caller
                    .check_and_remember(
                        &mut queue.permissions,
                        &entry.spec.asked_of_another(&entry.pack, subcommand),
                        &format!("{asked} on another player"),
                        now,
                    )
                    .map_err(Fault::not_permitted)?;
                other = Some(client);
            }
        }
        let Some(client) = other.or(caller.client) else {
            return Err(Fault::needs_player(format!(
                "{asked} needs a player: the console is not one"
            )));
        };
        let mark = world.reply_count();
        let outcome = {
            let mut run = entry
                .run
                .try_borrow_mut()
                .expect("a command reached a handler that was still running");
            let mut context = Context {
                world,
                registry,
                queue,
                tick,
                client: Some(client),
                declared: None,
                outcome: CommandOutcome::default(),
            };
            run(&mut context, client, &arguments);
            context.outcome
        };
        drain(registry, queue, world, tick);
        if let Some(other) = other {
            return caller.did_to_another(world, other, mark, &asked, outcome);
        }
        match outcome.failure {
            Some(message) => Err(Fault::from(message)),
            None => Ok(outcome.given.unwrap_or(CommandValue::None)),
        }
    }

    /// Runs the command that code called by `path` (`ship push`), as a typed line of it would run, and says how it went:
    /// what it replied is told as it always is, and is also the result's message.
    fn run_for_code(
        &mut self,
        path: &str,
        positional: &[CommandValue],
        keywords: &[(String, CommandValue)],
    ) -> FromCode {
        let mut words = path.split(' ');
        let name = words.next().unwrap_or_default();
        let subcommands: Vec<&str> = words.collect();
        let registry = self.registry;
        let spec = match name {
            HELP_COMMAND if !registry.commands.is_empty() => Some(help_spec()),
            PERM_COMMAND if !registry.commands.is_empty() => Some(perm_command::spec(true)),
            SHARED_COMMAND if !registry.commands.is_empty() => Some(shared_command::spec()),
            SCREEN_COMMAND if !registry.commands.is_empty() => Some(screen_spec()),
            FUNCTION_COMMAND if !registry.commands.is_empty() => {
                Some(shared_command::function_spec())
            }
            _ => registry.commands.get(name).map(|entry| entry.spec.clone()),
        };
        let Some(spec) = spec else {
            return FromCode::failed(Fault::no_such_command(format!(
                "there is no command {name}"
            )));
        };
        let items = match spec.items_of_call(&subcommands, positional, keywords) {
            Ok(items) => items,
            Err(message) => return FromCode::failed(Fault::bad_arguments(message)),
        };
        let mark = match self.caller.client {
            Some(_) => self.world.reply_count(),
            None => self.caller.console.len(),
        };
        let outcome = self.perform(&Call {
            name: name.to_owned(),
            items,
        });
        match outcome {
            Ok(value) => {
                let said: Vec<&str> = match self.caller.client {
                    Some(client) => self.world.replies_since(mark, client).collect(),
                    None => self.caller.console[mark..]
                        .iter()
                        .map(String::as_str)
                        .collect(),
                };
                FromCode {
                    value,
                    message: said.join("\n"),
                    reason: None,
                }
            }
            Err(fault) => FromCode::failed(fault),
        }
    }
}

/// Why a command did not run to its end: the words, and the identifier a script tells the reasons apart by.
struct Fault {
    reason: &'static str,
    message: String,
}

impl Fault {
    fn not_permitted(message: String) -> Self {
        Self {
            reason: "engine:not_permitted",
            message,
        }
    }

    fn bad_arguments(message: String) -> Self {
        Self {
            reason: "engine:bad_arguments",
            message,
        }
    }

    fn needs_player(message: String) -> Self {
        Self {
            reason: "engine:needs_player",
            message,
        }
    }

    fn no_such_command(message: String) -> Self {
        Self {
            reason: "engine:no_such_command",
            message,
        }
    }
}

/// A failure the command itself gave, or any other the host has no more to say about.
impl From<String> for Fault {
    fn from(message: String) -> Self {
        Self {
            reason: "engine:command_failed",
            message,
        }
    }
}

/// How a command that code called went: what it gave and said, or why it failed.
struct FromCode {
    value: CommandValue,
    message: String,
    /// `None` for a success.
    reason: Option<&'static str>,
}

impl FromCode {
    fn failed(fault: Fault) -> Self {
        Self {
            value: CommandValue::None,
            message: fault.message,
            reason: Some(fault.reason),
        }
    }
}

/// The server, to a line of code that is running: what it reads, what it is heard to print, and the commands it calls.
struct RunningCode<'line, 'host> {
    runner: &'line mut CommandRunner<'host>,
    me: Option<PlayerKey>,
    /// What the session of the line held when the line began, for the definitions a shared function is made from. `None`
    /// inside a shared function, which cannot make or change them.
    before: Option<Arc<KeptSession>>,
}

mod functions;
use functions::{Acting, Press, Spent};

mod screens;

impl RunningCode<'_, '_> {
    fn view(&self) -> ServerView<'_> {
        let observes = self
            .runner
            .caller
            .check(
                &self.runner.queue.permissions,
                &scripts::observe_permission().asked(),
                self.runner.world.world_tick(),
            )
            .is_ok();
        ServerView {
            world: self.runner.world,
            registry: self.runner.registry,
            me: self.me,
            observes,
        }
    }

    /// Says a read was refused, to the script and to whoever asks later why (`/perm why`).
    fn refused(&mut self, what: &str) -> ScriptError {
        let observe = scripts::observe_permission();
        let now = self.runner.world.world_tick();
        let refusal = self.runner.caller.check_and_remember(
            &mut self.runner.queue.permissions,
            &observe.asked(),
            &observe.typed(),
            now,
        );
        let reason =
            match self
                .runner
                .caller
                .check(&self.runner.queue.permissions, &observe.asked(), now)
            {
                Err(reason) => reason,
                Ok(()) => refusal.err().unwrap_or_default(),
            };
        ScriptError::new(
            ErrorKind::Permission,
            format!("you may not read {what}: {reason} ({})", observe.id),
        )
    }

    /// A call of `server.shared_variables` or of a variable it gave, as the one the script runs as, with what the shared
    /// function it is in was lent.
    fn shared_variables(&mut self, call: &ScriptCall) -> Result<ScriptValue, ScriptError> {
        if call.function == script_sharing::MAY {
            return self.variable_may(call);
        }
        let now = self.runner.world.world_tick();
        let caller = &self.runner.caller;
        let queue = &mut *self.runner.queue;
        let permissions = &mut queue.permissions;
        let asker = shared_command::asker(permissions, &caller.actor);
        let lent = caller
            .acting
            .last()
            .and_then(|function| function.lent(permissions));
        let only_lent = caller.pressed().is_some();
        let world = &*self.runner.world;
        let answered = script_sharing::answer(
            &mut queue.scripts.shared,
            (&asker, lent.as_ref(), only_lent),
            call,
            now,
            || {
                let create = scripts::create_shared_permission();
                caller
                    .check_and_remember(permissions, &create.asked(), &create.typed(), now)
                    .map_err(|refusal| {
                        let reason = caller
                            .check(permissions, &create.asked(), now)
                            .err()
                            .unwrap_or(refusal);
                        ScriptError::new(
                            ErrorKind::Permission,
                            format!(
                                "you may not create shared variables: {reason} ({})",
                                create.id
                            ),
                        )
                    })
            },
            &|owner| scripts::owner_handle(owner, world),
        );
        if call.function == script_sharing::DELETE
            && answered.is_ok()
            && let Some(ScriptValue::Data(KeptValue::Text(name))) = call.arguments.first()
        {
            let lost = queue
                .permissions
                .lose_loans_of(now, &self.runner.caller.actor, name);
            if let Err(ending) = lost {
                let said = format!("the loans of {name} are gone{ending}");
                self.runner.caller.tell(self.runner.world, &said);
            }
        }
        answered
    }

    /// `variable.may(player, verb)`: whether a player's own grants let them, with nothing that any function was lent. One
    /// may always ask it of oneself; of another it is for those who may look at who holds what on the variable.
    fn variable_may(&mut self, call: &ScriptCall) -> Result<ScriptValue, ScriptError> {
        let wrong = || {
            ScriptError::new(
                ErrorKind::Type,
                "may() takes a player and a verb, as 'write'",
            )
        };
        let [
            ScriptValue::Data(KeptValue::Text(name)),
            ScriptValue::Data(KeptValue::Integer(serial)),
            ScriptValue::Data(player),
            ScriptValue::Data(KeptValue::Text(verb)),
        ] = call.arguments.as_slice()
        else {
            return Err(wrong());
        };
        let serial = u64::try_from(*serial).map_err(|_| wrong())?;
        let player = scripts::player_of_reference(player).ok_or_else(wrong)?;
        let now = self.runner.world.world_tick();
        let permissions = &self.runner.queue.permissions;
        let store = &self.runner.queue.scripts.shared;
        let refused = |why: Refused| ScriptError::new(why.kind(), why.to_string());
        store.usable().map_err(refused)?;
        let variable = store.the_one(name, serial).map_err(refused)?;
        let verb = Verb::from_name(verb)
            .filter(|verb| Verb::OF_A_VARIABLE.contains(verb))
            .ok_or_else(|| {
                ScriptError::new(
                    ErrorKind::Value,
                    format!("a shared variable has no verb {verb}: it has read, write, share"),
                )
            })?;
        let of_oneself = match player {
            Thing::Player(key) => self.me == Some(key),
            Thing::Console => self.me.is_none(),
            _ => false,
        };
        let asker = shared_command::asker(permissions, &self.runner.caller.actor);
        if !of_oneself && !variable.is_known_to(&asker, now) {
            return Err(refused(Refused::MayNot {
                name: name.clone(),
                doing: "look at",
                owner: variable.owner,
                taken: None,
            }));
        }
        let may = match player {
            Thing::Console => true,
            Thing::Player(key) => {
                let them = shared_command::asker_of(permissions, Owner::Player(key));
                store.may(&them, name, serial, verb, now)
            }
            _ => store.granted_to_any_of(
                &permissions.ownerless_block_groups(),
                name,
                serial,
                verb,
                now,
            ),
        };
        Ok(ScriptValue::Boolean(may))
    }

    /// `player.may(command)`: whether a player may use a command, as the rules stand now. One may always ask it of oneself;
    /// of another it is for those who may observe other players.
    fn player_may(&mut self, call: &ScriptCall) -> Result<ScriptValue, ScriptError> {
        let wrong = || {
            ScriptError::new(
                ErrorKind::Type,
                "may() takes the name of a command, such as 'tp' or 'ship.push'",
            )
        };
        let value = |message: String| ScriptError::new(ErrorKind::Value, message);
        let ([ScriptValue::Text(typed)], true) =
            (call.arguments.as_slice(), call.keywords.is_empty())
        else {
            return Err(wrong());
        };
        let receiver = call.receiver.expect("a method of a player has one");
        let (thing, own, observes) = {
            let view = self.view();
            let thing = view
                .thing(receiver)?
                .expect("an id that stands for a player is a thing");
            let own = match thing {
                Thing::Player(key) => self.me == Some(key),
                Thing::Console => self.me.is_none(),
                _ => false,
            };
            (thing, own, view.observes)
        };
        if !own && !observes {
            return Err(self.refused("what another player may do"));
        }
        let nodes = all_nodes(self.runner.registry);
        let id = match perm_words::target(typed, &nodes).map_err(value)? {
            Target::Command(id) => id,
            _ => {
                return Err(value(format!(
                    "may() asks about one command: {typed} names several"
                )));
            }
        };
        let node = nodes
            .iter()
            .find(|node| node.id == id)
            .ok_or_else(|| value(format!("there is no command {typed}")))?;
        if !node.runs {
            let below = nodes
                .iter()
                .find(|other| {
                    other.runs
                        && other.id.pack() == id.pack()
                        && other.id.path().len() > id.path().len()
                        && other.id.path().starts_with(id.path())
                })
                .map_or_else(String::new, |other| {
                    format!(", as {}", other.id.path().join("."))
                });
            return Err(value(format!(
                "/{} does nothing by itself: name one of its subcommands{below}",
                id.path().join(" ")
            )));
        }
        let asked = node.asked();
        let now = self.runner.world.world_tick();
        let permissions = &self.runner.queue.permissions;
        Ok(ScriptValue::Boolean(match thing {
            Thing::Player(key) => permissions.key_may(&key, &asked, now),
            Thing::Console => true,
            _ => permissions.ownerless_block_may(&asked, now),
        }))
    }

    /// `_run_command(path, ...)`: runs a command for the script and gives `(ok, value, message, reason)`.
    fn command_for_script(&mut self, call: ScriptCall) -> Result<ScriptValue, ScriptError> {
        let wrong = |message: &str| ScriptError::new(ErrorKind::Type, message);
        let mut arguments = call.arguments.iter();
        let Some(ScriptValue::Text(path)) = arguments.next() else {
            return Err(wrong(
                "the first argument of a command's function is its path",
            ));
        };
        let (positional, keywords) = {
            let view = self.view();
            let positional = arguments
                .map(|value| view.command_argument(value))
                .collect::<Result<Vec<_>, _>>()?;
            let keywords = call
                .keywords
                .iter()
                .map(|(name, value)| Ok((name.clone(), view.command_argument(value)?)))
                .collect::<Result<Vec<_>, ScriptError>>()?;
            (positional, keywords)
        };
        if self.runner.spent.commands_called >= scripts::MAXIMUM_COMMANDS_PER_RUN {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!(
                    "a run may call at most {} commands",
                    scripts::MAXIMUM_COMMANDS_PER_RUN
                ),
            ));
        }
        self.runner.spent.commands_called += 1;
        let went = self.runner.run_for_code(path, &positional, &keywords);
        Ok(ScriptValue::Tuple(vec![
            ScriptValue::Boolean(went.reason.is_none()),
            scripts::script_value(&went.value),
            ScriptValue::Text(went.message),
            went.reason.map_or(ScriptValue::None, ScriptValue::text),
        ]))
    }
}

impl ScriptWorld for RunningCode<'_, '_> {
    fn global(&mut self, name: &str) -> Result<Option<ScriptValue>, ScriptError> {
        self.view().global(name)
    }

    fn attribute(
        &mut self,
        object: ObjectId,
        name: &str,
    ) -> Result<Option<ScriptValue>, ScriptError> {
        match self.view().attribute(object, name) {
            Ok(value) => Ok(value),
            Err(Unread::Error(error)) => Err(error),
            Err(Unread::NotForYou(what)) => Err(self.refused(&what)),
        }
    }

    fn call(&mut self, call: ScriptCall) -> Result<ScriptValue, ScriptError> {
        if call.receiver.is_none() && script_screens::FUNCTIONS.contains(&call.function.as_str()) {
            self.screens(&call)
        } else if call.receiver.is_none()
            && script_sharing::FUNCTIONS.contains(&call.function.as_str())
        {
            self.shared_variables(&call)
        } else if call.receiver.is_none()
            && script_functions::FUNCTIONS.contains(&call.function.as_str())
        {
            self.shared_functions(&call)
        } else if call.receiver.is_none() && call.function == scripts::RUN_COMMAND_FUNCTION {
            self.command_for_script(call)
        } else if call.receiver.is_none() && call.function == script_sharing::OWNER {
            self.view().owner_from_key(&call)
        } else if call.receiver.is_none() && call.function == scripts::CALLING_PLAYER_FUNCTION {
            // (to a button's function it is who pressed, though it runs as its owner)
            Ok(match self.runner.caller.pressed() {
                Some(press) => {
                    scripts::owner_handle(Owner::Player(press.presser), self.runner.world)
                }
                None => self.view().calling_player(),
            })
        } else if call.function == scripts::MAY_METHOD
            && call.receiver.is_some_and(scripts::is_a_player)
        {
            self.player_may(&call)
        } else if call.receiver.is_none() && call.function == scripts::DESCRIBE_FUNCTION {
            let [value] = call.arguments.as_slice() else {
                return Err(ScriptError::new(ErrorKind::Type, "help() takes one thing"));
            };
            let lines = self.view().describe(value)?;
            Ok(ScriptValue::List(
                lines.into_iter().map(ScriptValue::Text).collect(),
            ))
        } else {
            self.view().call(&call)
        }
    }

    fn printed(&mut self, text: &str) {
        // (what is handed over is told at once, so that it comes before the replies of what is called next)
        // (what a button's function prints is for who pressed it)
        let presser = self.runner.caller.pressed().map(|press| press.client);
        for line in text.lines() {
            match presser {
                Some(client) => self.runner.world.reply(client, line),
                None => self.runner.caller.tell(self.runner.world, line),
            }
        }
    }
}

impl HoleRunner for CommandRunner<'_> {
    fn command(&mut self, sigil: Sigil, call: &Call) -> Result<CommandValue, String> {
        if sigil != Sigil::Server {
            return Err(
                "a command of the window can only be run by the window, before the line is sent"
                    .to_owned(),
            );
        }
        self.perform(call).map_err(|fault| fault.message)
    }

    fn code(&mut self, code: &str) -> Result<CommandValue, String> {
        let now = self.world.world_tick();
        self.caller.check_and_remember(
            &mut self.queue.permissions,
            &scripts::run_permission().asked(),
            &scripts::run_permission().typed(),
            now,
        )?;
        let (owner, me) = match &self.caller.actor {
            Actor::Console => (Owner::Console, None),
            Actor::Player { key, .. } => (Owner::Player(*key), Some(*key)),
        };
        let mut loan = self.queue.scripts.lend(owner, now)?;
        let in_a_hole = !self.line_is_code;
        let before = Some(loan.kept_before());
        let mut running = RunningCode {
            runner: self,
            me,
            before,
        };
        let gave = loan.run(code, in_a_hole, &mut running);
        let notices = loan.take_notices();
        self.queue.scripts.take_back(loan);
        for line in notices {
            self.caller.tell(self.world, &line);
        }
        let (value, shown) = gave?;
        self.shown = shown;
        Ok(value)
    }
}

/// The command for what a player does about screens other than press them.
pub(crate) const SCREEN_COMMAND: &str = "screen";

fn screen_spec() -> CommandSpec {
    CommandSpec::new(SCREEN_COMMAND, "deals with screens others have shown you")
        .class(CommandClass::Change)
        .subcommand(CommandSpec::new(
            "dismiss",
            "takes down every screen other players have shown you",
        ))
}

/// The name of the command the host provides itself.
pub(crate) const HELP_COMMAND: &str = "help";

/// The pack of the host's own commands: the engine.
const HELP_PACK: &str = "engine";

/// The pack of the command of that name.
fn pack_of<'registry>(registry: &'registry Registry, name: &str) -> &'registry str {
    registry
        .commands
        .get(name)
        .map_or(HELP_PACK, |entry| entry.pack.as_str())
}

/// Every command and subcommand there is, the host's own among them, and the permissions that are no command (running code).
fn all_nodes(registry: &Registry) -> Vec<CommandNode> {
    command_list(registry)
        .into_iter()
        .flat_map(|spec| spec.nodes(pack_of(registry, spec.name())))
        .chain(scripts::permission_nodes())
        .collect()
}

/// The commands there are, as the caller sees them: without what they may not use. `/perm` is listed only for one who can do
/// something with it besides asking what they are.
fn commands_seen_by(
    registry: &Registry,
    permissions: &Permissions,
    caller: &Caller<'_>,
    now: u64,
) -> Vec<CommandSpec> {
    let allowed = |asked: &Asked| permissions.decide(&caller.actor, asked, now).allowed;
    command_list(registry)
        .into_iter()
        .filter_map(|spec| {
            if spec.name() == PERM_COMMAND {
                perm_command::spec(permissions.offers_setup())
                    .seen_by(HELP_PACK, &allowed)
                    .filter(CommandSpec::has_subcommands)
            } else {
                spec.seen_by(pack_of(registry, spec.name()), &allowed)
            }
        })
        .collect()
}

fn help_spec() -> CommandSpec {
    CommandSpec::new(
        HELP_COMMAND,
        "lists the commands; /help NAME says what one does",
    )
    .class(CommandClass::Read)
    .argument(Argument::word("command").optional())
}

/// Every command, the host's own `/help` and `/perm` among them (when there are others), in order of name.
fn command_list(registry: &Registry) -> Vec<CommandSpec> {
    if registry.commands.is_empty() {
        return Vec::new();
    }
    let mut specs: Vec<CommandSpec> = registry
        .commands
        .values()
        .map(|entry| entry.spec.clone())
        .collect();
    specs.push(help_spec());
    specs.push(perm_command::spec(true));
    specs.push(shared_command::spec());
    specs.push(shared_command::function_spec());
    specs.push(screen_spec());
    specs.sort_by_key(CommandSpec::name);
    specs
}

/// The replies to `/help`: a line for every command the caller may use, or the lines of the one named (or of a subcommand of
/// it). Asking about what is not there, or what is not for them, fails. `/help perm` says how rules decide to one who deals in
/// them.
fn help(
    registry: &Registry,
    permissions: &Permissions,
    caller: &Caller<'_>,
    words: &[&str],
    now: u64,
) -> Result<Vec<String>, String> {
    let specs = commands_seen_by(registry, permissions, caller, now);
    let help_line = || format!("{}: {}", help_spec().usage(), help_spec().summary());
    match words {
        [] => Ok(specs
            .iter()
            .map(|spec| format!("{}: {}", spec.listing(), spec.summary()))
            .collect()),
        [wanted, path @ ..] => {
            let wanted = wanted.strip_prefix('/').unwrap_or(wanted);
            match specs.iter().find(|spec| spec.name() == wanted) {
                // (more words than the command has subcommands: what `/help` itself says it takes)
                Some(spec) => {
                    let mut lines = spec.describe(path).ok_or_else(help_line)?;
                    let pack = pack_of(registry, spec.name());
                    for named in spec.paths_that_name_a_player(path) {
                        let of_another = spec.asked_of_another(pack, &named[1..]);
                        if caller.check(permissions, &of_another, now).is_ok() {
                            lines.push(format!(
                                "add player=NAME to /{} to do it to another player (permission {}.{OTHERS})",
                                named.join(" "),
                                named.join(".")
                            ));
                        }
                    }
                    if spec.name() == PERM_COMMAND
                        && path.is_empty()
                        && (spec.has_subcommand("why") || spec.has_subcommand("grant"))
                    {
                        lines.extend(
                            [A_BAN_WINS, NARROWER_WINS, A_DENY_GOES_DOWN].map(str::to_owned),
                        );
                    }
                    Ok(lines)
                }
                None if path.is_empty() => match command_list(registry)
                    .iter()
                    .find(|spec| spec.name() == wanted)
                {
                    // it is there, but it is not in the list of what they may use
                    Some(spec) => {
                        let pack = pack_of(registry, spec.name());
                        caller
                            .check(permissions, &spec.asked(pack, &[]), now)
                            .map_err(|reason| refusal(&typed(spec, &[]), &reason))?;
                        // either some of it is theirs (`/perm`, for one who may only ask what they are) or none of it is
                        let spec = if spec.name() == PERM_COMMAND {
                            perm_command::spec(permissions.offers_setup())
                        } else {
                            spec.clone()
                        };
                        spec.seen_by(pack, &|asked| {
                            permissions.decide(&caller.actor, asked, now).allowed
                        })
                        .ok_or_else(|| format!("you may not use any of /{wanted}"))?
                        .describe(path)
                        .ok_or_else(help_line)
                    }
                    None => Err(format!("there is no command {wanted}; /help lists them")),
                },
                None => Err(help_line()),
            }
        }
    }
}

fn dispatch_message(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    client: ClientId,
    kind: &NamespacedId,
    payload: &[u8],
) {
    // The engine's own message: an answer to a question.
    if *kind == PromptAnswer::kind() {
        answer_prompt(registry, queue, world, tick, client, payload);
        return;
    }
    if *kind == UiResponse::kind() {
        respond_to_form(registry, queue, world, tick, client, payload);
        return;
    }
    if *kind == HoleRequest::kind() {
        answer_hole(registry, queue, world, tick, client, payload);
        return;
    }
    let Some(run) = registry
        .messages
        .get(kind)
        .and_then(|entry| entry.run.as_ref())
    else {
        return; // another game's, or one the server only sends: ignored
    };
    {
        let mut run = run
            .try_borrow_mut()
            .expect("a message reached a handler that was still running");
        let mut context = Context {
            world: &mut *world,
            registry,
            queue: &mut *queue,
            tick,
            client: Some(client),
            declared: None,
            outcome: CommandOutcome::default(),
        };
        if !run(&mut context, client, payload) {
            registry.malformed_messages.fetch_add(1, Ordering::Relaxed);
        }
    }
    drain(registry, queue, world, tick);
}

/// Runs the line of a `/` command, the holes in it first. The commands reply to the player as they go; the error is why the
/// line did not run to its end.
fn run_line(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    caller: Caller<'_>,
    text: &str,
) -> Result<CommandValue, String> {
    // the slash is not needed: a line is a command whatever its first character, but `>` is code
    let text = text.trim_start();
    let (sigil, text) = match text.strip_prefix('>') {
        Some(code) => (Sigil::Code, code),
        None => (Sigil::Server, text.strip_prefix('/').unwrap_or(text)),
    };
    let line = line_language::scan(sigil, text).map_err(|error| error.to_string())?;
    let mut runner = CommandRunner {
        registry,
        queue,
        world,
        tick,
        caller,
        shown: None,
        line_is_code: sigil == Sigil::Code,
        spent: Spent::default(),
    };
    let evaluated = line_language::evaluate(&line, &mut runner);
    // (a line may have changed a mark, which the line under another player's screen says)
    screens::refresh_lines(runner.registry, runner.queue, runner.world);
    screens::send_pending(runner.queue, runner.world);
    let value = evaluated.map_err(|failure| failure.to_string())?;
    if sigil == Sigil::Code
        && let Some(shown) = runner.shown.take()
    {
        runner.caller.tell(runner.world, &shown);
    }
    Ok(value)
}

/// The player behind a client, as an actor. `None` for one the world does not know.
fn actor_of(world: &ServerWorld, client: ClientId) -> Option<Actor> {
    Some(Actor::Player {
        key: world.player_key(client)?,
        nickname: world.nickname(client)?.clone(),
    })
}

/// The window asks what a command of a hole it is waiting for gives. The command runs as a typed one does; its value, or why
/// it failed, goes back in the answer (the window says the failure, naming the hole of its own line).
fn answer_hole(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    client: ClientId,
    payload: &[u8],
) {
    let Ok(HoleRequest { request, line }) = HoleRequest::decode(payload) else {
        registry.malformed_messages.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let Some(actor) = actor_of(world, client) else {
        return;
    };
    let caller = Caller {
        actor,
        client: Some(client),
        console: &mut Vec::new(),
        acting: Vec::new(),
    };
    let outcome = run_line(registry, queue, world, tick, caller, &line).and_then(|value| {
        // (a value that no hole could take is not sent)
        value.check_it_fits_a_hole()?;
        Ok(value)
    });
    world.send(
        Audience::Client(client),
        HoleAnswer::kind(),
        HoleAnswer { request, outcome }.encode(),
    );
}

/// A player answers a question: if it is one that was asked of them and the option is one it has, it is over,
/// their client is told so, and the plugins hear the answer. Anything else is ignored (a message that cannot
/// be read is counted, like any other).
fn answer_prompt(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    client: ClientId,
    payload: &[u8],
) {
    let Ok(answer) = PromptAnswer::decode(payload) else {
        registry.malformed_messages.fetch_add(1, Ordering::Relaxed);
        return;
    };
    if !queue.prompts.answer(client, answer.id, answer.choice) {
        return;
    }
    world.send(
        Audience::Client(client),
        PromptClosed::kind(),
        PromptClosed(answer.id).encode(),
    );
    emit_and_drain(
        registry,
        queue,
        world,
        tick,
        PromptAnswered {
            client,
            prompt: answer.id,
            choice: answer.choice as usize,
        },
    );
}

/// A player does something with a screen: if it is open for them and the button is one it has, as they saw it (or the
/// screen takes input and they put it away), whoever's screen it is hears of it, and one that was put away is closed on
/// their window too. Anything else is ignored (a message that cannot be read is counted, like any other).
fn respond_to_form(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    client: ClientId,
    payload: &[u8],
) {
    let Ok(response) = UiResponse::decode(payload) else {
        registry.malformed_messages.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let Some(owner) = queue.forms.get(client, response.id).map(|open| open.owner) else {
        return;
    };
    if !queue.forms.respond(client, &response, world.world_tick()) {
        return;
    }
    if response.action == UiAction::Dismissed {
        send_screen_closed(world, client, response.id);
    }
    if owner != FormOwner::Game {
        match &response.action {
            UiAction::Pressed(action) => {
                screens::press(registry, queue, world, tick, (client, response.id), action);
            }
            UiAction::Dismissed => queue.script_screens.prune(&queue.forms),
        }
        return;
    }
    emit_and_drain(
        registry,
        queue,
        world,
        tick,
        UiResponded {
            client,
            form: response.id,
            action: response.action,
        },
    );
}

fn emit_and_drain<E: crate::event::Event>(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    event: E,
) {
    queue.events.push_back(Queued {
        type_id: TypeId::of::<E>(),
        payload: Box::new(event),
    });
    drain(registry, queue, world, tick);
}

impl GameLogic for PluginHost {
    fn entity_catalog(&self) -> Arc<EntityCatalog> {
        Arc::clone(&self.registry.catalog)
    }

    fn client_joined(&mut self, client: ClientId, world: &mut ServerWorld) {
        self.prepare(world);
        if let Some(key) = world.player_key(client) {
            self.queue.scripts.joined(client, key);
        }
        let tick = world.tick();
        emit_and_drain(
            &self.registry,
            &mut self.queue,
            world,
            tick,
            PlayerJoined { client },
        );
    }

    fn client_left(&mut self, client: ClientId, world: &mut ServerWorld) {
        self.prepare(world);
        self.queue.prompts.forget(client);
        // a screen goes when its owner does, whoever it was up for
        if let Some(key) = self.queue.scripts.key_of(client) {
            let owner = FormOwner::Script(Owner::Player(key));
            let closed = self.queue.forms.close_all(|_, _, open| open.owner == owner);
            for (viewer, id) in closed {
                if viewer != client {
                    send_screen_closed(world, viewer, id);
                }
            }
        }
        self.queue.forms.forget(client);
        self.queue.script_screens.prune(&self.queue.forms);
        self.queue.scripts.left(client);
        let tick = world.tick();
        emit_and_drain(
            &self.registry,
            &mut self.queue,
            world,
            tick,
            PlayerLeft { client },
        );
    }

    fn message_received(
        &mut self,
        client: ClientId,
        kind: &NamespacedId,
        payload: &[u8],
        world: &mut ServerWorld,
    ) {
        self.prepare(world);
        let tick = world.tick();
        dispatch_message(
            &self.registry,
            &mut self.queue,
            world,
            tick,
            client,
            kind,
            payload,
        );
    }

    fn console_command(&mut self, text: &str, world: &mut ServerWorld) -> Vec<String> {
        self.prepare(world);
        let tick = world.tick();
        let Self {
            registry, queue, ..
        } = self;
        let mut said = Vec::new();
        let caller = Caller {
            actor: Actor::Console,
            client: None,
            console: &mut said,
            acting: Vec::new(),
        };
        if let Err(failure) = run_line(registry, queue, world, tick, caller, text) {
            said.push(failure);
        }
        said
    }

    fn command_received(&mut self, client: ClientId, text: &str, world: &mut ServerWorld) {
        self.prepare(world);
        let tick = world.tick();
        let Self {
            registry, queue, ..
        } = self;
        let Some(actor) = actor_of(world, client) else {
            return;
        };
        let caller = Caller {
            actor,
            client: Some(client),
            console: &mut Vec::new(),
            acting: Vec::new(),
        };
        if let Err(failure) = run_line(registry, queue, world, tick, caller, text) {
            world.reply(client, &failure);
        }
    }

    fn tick(&mut self, tick: Tick, world: &mut ServerWorld) {
        self.prepare(world);
        self.tick = tick;
        let Self {
            registry, queue, ..
        } = self;
        for phase in Phase::ALL {
            for &index in &registry.run_order[phase.index()] {
                let entry = &registry.systems[index];
                let mut runner = entry
                    .run
                    .try_borrow_mut()
                    .expect("a system was started while it was still running");
                match &mut *runner {
                    Runner::Normal(run) => {
                        let mut context = Context {
                            world: &mut *world,
                            registry,
                            queue: &mut *queue,
                            tick,
                            client: None,
                            declared: Some(&entry.spec),
                            outcome: CommandOutcome::default(),
                        };
                        run(&mut context);
                    }
                    Runner::Mind(run) => {
                        let mut intents: Vec<Intent> = Vec::new();
                        run(&mut MindContext {
                            tick,
                            intents: &mut intents,
                        });
                        drop(runner);
                        for intent in intents {
                            dispatch_message(
                                registry,
                                queue,
                                world,
                                tick,
                                intent.client,
                                &intent.kind,
                                &intent.payload,
                            );
                        }
                        drain(registry, queue, world, tick);
                        continue;
                    }
                }
                drop(runner);
                drain(registry, queue, world, tick);
            }
        }
        queue.delivered = 0;
        queue.halted = false;
    }

    /// Whether any plugin has work in hand (see [`Registrar::pending_work`]).
    fn work_pending(&self) -> bool {
        self.registry.pending_work.iter().any(|pending| pending())
    }

    /// What makes the far files the plugins keep for the ships a save writes the files of, in the order of the files' names: none if no plugin keeps any.
    fn far_file_maker(&self) -> Option<FarFileMaker> {
        if self.registry.far_file_savers.is_empty() {
            return None;
        }
        let savers = Arc::clone(&self.registry.far_file_savers);
        Some(Arc::new(move |ships: &[SavedShip], format: &ShipFormat| {
            let mut files: Vec<(FarFileName, Vec<u8>)> = savers
                .iter()
                .flat_map(|saver| saver(ships, format))
                .collect();
            files.sort_by_key(|(name, _)| (name.grid, name.serial));
            files
        }))
    }

    /// What the plugins save, and what is saved of scripts, in the order of the sections' identifiers: the bytes of a saved
    /// world must not depend on the order the plugins were listed or registered in.
    fn save_sections(&self) -> Vec<Section> {
        let mut sections: Vec<Section> = self
            .registry
            .saves
            .iter()
            .flat_map(|entry| (entry.write)())
            .collect();
        sections.extend(self.queue.scripts.section());
        sections.extend(self.queue.scripts.shared.section());
        sections.extend(self.queue.scripts.functions.section());
        sections.sort_by(|first, second| first.identifier.cmp(&second.identifier));
        sections
    }
}
