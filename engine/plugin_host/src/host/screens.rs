//! What a script does with screens, and what a press of a button of one runs (`docs/specs/screens-spec.md`). Which screens
//! are open is [`crate::forms`]'s and what each is made of is [`crate::script_screens`]'s.

use std::collections::BTreeMap;

use protocol::{ClientId, PlayerKey, Tick};
use script_host::{ErrorKind, KeptValue, ScriptCall, ScriptError, ScriptValue};
use server::ServerWorld;

use super::functions::{Acting, Press, Spent, failure_words};
use super::{Caller, CommandRunner, RunningCode, actor_of, all_nodes, run_line};
use crate::command::CommandNode;
use crate::command::OTHERS;
use crate::context::{Queue, send_screen, send_screen_closed};
use crate::forms::{FormId, FormOwner, MAXIMUM_SENDER_LINE, Sender};
use crate::perm_words;
use crate::permission::Actor;
use crate::registry::Registry;
use crate::rules::Target;
use crate::script_data::Thing;
use crate::script_functions::{data_of, wrong};
use crate::script_screens::{
    self, ALL, Bound, CLOSE, IS_OPEN, MAXIMUM_ACTIONS, PRESSED, REPLACE, SET, SHOW, ScriptScreen,
    closed,
};
use crate::scripts::{self, Owner};

fn error(kind: ErrorKind, message: impl Into<String>) -> ScriptError {
    ScriptError::new(kind, message)
}

/// For each action `show` was given, its name and, for a shared function, which.
type Wired = Vec<(String, Option<(String, u64)>)>;

/// The most times one run may show and change screens.
const MAXIMUM_SCREEN_CHANGES: u32 = 100;

/// What a target of a mark is to the one a screen is shown to, and whether it reaches another player.
fn in_words(target: &Target, nodes: &[CommandNode]) -> (bool, String) {
    match target {
        Target::Command(id) => {
            let words = nodes
                .iter()
                .find(|node| node.id == *id)
                .map_or_else(|| target.to_string(), CommandNode::typed);
            (id.path().last().is_some_and(|last| last == OTHERS), words)
        }
        Target::Below(id) => (false, format!("everything under /{}", id.path().join(" "))),
        other => (false, other.to_string()),
    }
}

/// The line that says whose a screen is and what its buttons may use. What reaches another player comes first, and a list
/// too long for the line says how many it leaves out.
fn line_of(name: &str, has_buttons: bool, mut used: Vec<(bool, String)>) -> String {
    used.sort_by(|a, b| (!a.0, &a.1).cmp(&(!b.0, &b.1)));
    used.dedup();
    if !has_buttons {
        return format!("From {name}.");
    }
    if used.is_empty() {
        return format!("From {name}. Its buttons may use no commands.");
    }
    let mut line = format!("From {name}. Its buttons may use: ");
    // (room for the words that say how many are left out)
    let room = MAXIMUM_SENDER_LINE - 32;
    for (index, (_, words)) in used.iter().enumerate() {
        if line.len() + words.len() + 2 > room {
            line.push_str(&format!(" and {} more", used.len() - index));
            break;
        }
        if index > 0 {
            line.push_str(", ");
        }
        line.push_str(words);
    }
    line
}

/// The line under another player's screen: whose it is, and what its buttons may use.
fn sender(
    queue: &Queue,
    world: &ServerWorld,
    nodes: &[CommandNode],
    screen: &ScriptScreen,
) -> Sender {
    let name = match screen.owner {
        Owner::Console => "the console".to_owned(),
        Owner::Player(key) => perm_words::client_of(world, &key)
            .and_then(|client| world.nickname(client))
            .map_or_else(|| "a player".to_owned(), |name| name.as_str().to_owned()),
    };
    let buttons = screen.template.actions();
    let used = buttons
        .iter()
        .filter_map(|action| match screen.actions.get(*action)? {
            Bound::Shared { name, source, .. } => {
                (queue.permissions.function_powers()).of(name, screen.owner, source)
            }
            Bound::Own => None,
        })
        .flat_map(|powers| powers.ceiling.iter().flatten())
        .map(|target| in_words(target, nodes))
        .collect();
    let line = line_of(&name, !buttons.is_empty(), used);
    Sender { name, line }
}

/// Sends the screens that code has shown or changed since they were last sent.
pub(super) fn send_pending(queue: &mut Queue, world: &mut ServerWorld) {
    for (client, id) in std::mem::take(&mut queue.screens_to_send) {
        send_screen(world, &queue.forms, client, id);
    }
}

/// Says again, under each screen of another player's that is up, what its buttons may use, where that has changed.
pub(super) fn refresh_lines(registry: &Registry, queue: &mut Queue, world: &mut ServerWorld) {
    if queue.script_screens.0.is_empty() {
        return;
    }
    let nodes = all_nodes(registry);
    let changed: Vec<(ClientId, FormId, Sender)> = queue
        .script_screens
        .0
        .iter()
        .filter(|(_, screen)| screen.owner != Owner::Player(screen.viewer))
        .filter_map(|(id, screen)| {
            let open = queue.forms.get(screen.client, *id)?;
            let now = sender(queue, world, &nodes, screen);
            (open.from.as_ref() != Some(&now)).then_some((screen.client, *id, now))
        })
        .collect();
    for (client, id, from) in changed {
        let Some(shown) = queue.forms.get(client, id).map(|open| open.screen.clone()) else {
            continue;
        };
        if queue.forms.update(client, id, shown, Some(from)).is_ok() {
            queue.screens_to_send.insert((client, id));
        }
    }
}

/// The number of a screen, as the prelude holds it.
fn number_of(value: &KeptValue, call: &ScriptCall) -> Result<FormId, ScriptError> {
    match value {
        KeptValue::Integer(number) => u64::try_from(*number)
            .map(FormId::new)
            .map_err(|_| wrong(call)),
        _ => Err(wrong(call)),
    }
}

/// What `show` was given for the actions.
fn bindings(value: &KeptValue, call: &ScriptCall) -> Result<Wired, ScriptError> {
    let KeptValue::List(entries) = value else {
        return Err(wrong(call));
    };
    if entries.len() > MAXIMUM_ACTIONS {
        return Err(error(
            ErrorKind::Value,
            format!("a screen has at most {MAXIMUM_ACTIONS} actions"),
        ));
    }
    entries
        .iter()
        .map(|entry| {
            let (KeptValue::List(parts) | KeptValue::Tuple(parts)) = entry else {
                return Err(wrong(call));
            };
            let [KeptValue::Text(action), function, serial] = parts.as_slice() else {
                return Err(error(
                    ErrorKind::Type,
                    "actions is a dictionary of names and functions",
                ));
            };
            if !ui::is_name(action) {
                return Err(error(
                    ErrorKind::Value,
                    format!("an action's name is letters, digits and _: not {action:?}"),
                ));
            }
            let function = match (function, serial) {
                (KeptValue::None, KeptValue::None) => None,
                (KeptValue::Text(name), KeptValue::Integer(serial)) => Some((
                    name.clone(),
                    u64::try_from(*serial).map_err(|_| wrong(call))?,
                )),
                _ => return Err(wrong(call)),
            };
            Ok((action.clone(), function))
        })
        .collect()
}

impl RunningCode<'_, '_> {
    /// Whose screens the code that runs makes and changes.
    fn screen_owner(&self) -> Owner {
        match &self.runner.caller.actor {
            Actor::Console => Owner::Console,
            Actor::Player { key, .. } => Owner::Player(*key),
        }
    }

    /// A screen as the prelude makes its object: its number, who sees it and whose it is.
    fn screen_found(&self, id: FormId, viewer: PlayerKey, owner: Owner) -> ScriptValue {
        ScriptValue::Tuple(vec![
            ScriptValue::Data(KeptValue::Integer(id.get() as i64)),
            scripts::owner_handle(Owner::Player(viewer), self.runner.world),
            scripts::owner_handle(owner, self.runner.world),
        ])
    }

    /// A call of `server.screens` or of a screen it gave.
    pub(super) fn screens(&mut self, call: &ScriptCall) -> Result<ScriptValue, ScriptError> {
        let data = data_of(call)?;
        match self.runner.caller.pressed() {
            // a button's function touches the screen it was pressed on and no other
            Some(press) => {
                let pressed = press.screen;
                if call.function == PRESSED {
                    let owner = self.screen_owner();
                    let queue = &*self.runner.queue;
                    let screen = queue.script_screens.open(&queue.forms, owner, pressed)?;
                    return Ok(self.screen_found(pressed, screen.viewer, owner));
                }
                let on_it = [SET, REPLACE, CLOSE, IS_OPEN].contains(&call.function.as_str())
                    && data
                        .first()
                        .is_some_and(|number| number_of(number, call).ok() == Some(pressed));
                if !on_it {
                    return Err(error(
                        ErrorKind::Permission,
                        "a function run by a button reaches only the screen it was pressed on",
                    ));
                }
            }
            // (a shared function runs in a session that is gone when it returns, as whoever called it)
            None => {
                if !self.runner.caller.acting.is_empty() || call.function == PRESSED {
                    return Err(error(
                        ErrorKind::Permission,
                        "a shared function cannot show or change screens",
                    ));
                }
            }
        }
        match (call.function.as_str(), data.as_slice()) {
            (SHOW, [viewer, tree, actions, values]) => {
                let actions = bindings(actions, call)?;
                self.show_screen(viewer, tree, actions, values)
            }
            (SET, [number, values]) => {
                let id = number_of(number, call)?;
                let values = script_screens::values(values)?;
                self.change_screen(id, |screen| {
                    screen.values = screen.with_set(values)?;
                    Ok(())
                })
            }
            (REPLACE, [number, tree]) => {
                let id = number_of(number, call)?;
                let template = script_screens::screen(tree, &self.runner.queue.screen_files)?;
                self.change_screen(id, |screen| {
                    screen.check_actions(&template)?;
                    screen.replace(template)
                })
            }
            (CLOSE, [number]) => {
                let id = number_of(number, call)?;
                self.close_screen(id);
                Ok(ScriptValue::None)
            }
            (IS_OPEN, [number]) => {
                let id = number_of(number, call)?;
                let owner = self.screen_owner();
                let queue = &*self.runner.queue;
                let open = queue.script_screens.open(&queue.forms, owner, id).is_ok();
                Ok(ScriptValue::Boolean(open))
            }
            (ALL, []) => {
                let owner = self.screen_owner();
                let queue = &mut *self.runner.queue;
                queue.script_screens.prune(&queue.forms);
                let mine: Vec<(FormId, PlayerKey)> = queue
                    .script_screens
                    .0
                    .iter()
                    .filter(|(_, screen)| screen.owner == owner)
                    .map(|(id, screen)| (*id, screen.viewer))
                    .collect();
                Ok(ScriptValue::List(
                    mine.into_iter()
                        .map(|(id, viewer)| self.screen_found(id, viewer, owner))
                        .collect(),
                ))
            }
            _ => Err(wrong(call)),
        }
    }

    fn show_screen(
        &mut self,
        viewer: &KeptValue,
        tree: &KeptValue,
        actions: Wired,
        values: &KeptValue,
    ) -> Result<ScriptValue, ScriptError> {
        self.count_a_screen_change()?;
        let Some(Thing::Player(viewer)) = scripts::player_of_reference(viewer) else {
            return Err(error(
                ErrorKind::Type,
                "a screen is shown to a player: show(player, tree)",
            ));
        };
        let client = perm_words::client_of(self.runner.world, &viewer)
            .ok_or_else(|| error(ErrorKind::Missing, "that player is not here"))?;
        let owner = self.screen_owner();
        let to_another = owner != Owner::Player(viewer);
        if to_another {
            self.may_show_to_others()?;
        }
        let template = script_screens::screen(tree, &self.runner.queue.screen_files)?;
        let values = script_screens::values(values)?;
        let actions = actions
            .into_iter()
            .map(|(action, function)| {
                let bound = if to_another {
                    self.shared_of_ones_own(owner, &action, function)?
                } else {
                    Bound::Own
                };
                Ok((action, bound))
            })
            .collect::<Result<BTreeMap<String, Bound>, ScriptError>>()?;
        let screen = ScriptScreen::new((owner, client, viewer), template, values, actions)?;
        let filled = screen.filled()?;
        let from = to_another.then(|| {
            let nodes = all_nodes(self.runner.registry);
            sender(self.runner.queue, self.runner.world, &nodes, &screen)
        });
        let queue = &mut *self.runner.queue;
        queue.script_screens.prune(&queue.forms);
        let id = queue
            .forms
            .show(
                (client, Owner::Player(viewer)),
                FormOwner::Script(owner),
                filled,
                from,
            )
            .map_err(|refused| error(ErrorKind::Value, refused.to_string()))?;
        queue.script_screens.0.insert(id, screen);
        queue.screens_to_send.insert((client, id));
        Ok(self.screen_found(id, viewer, owner))
    }

    fn count_a_screen_change(&mut self) -> Result<(), ScriptError> {
        if self.runner.spent.screen_changes >= MAXIMUM_SCREEN_CHANGES {
            return Err(error(
                ErrorKind::Runtime,
                format!("a run may show and change screens at most {MAXIMUM_SCREEN_CHANGES} times"),
            ));
        }
        self.runner.spent.screen_changes += 1;
        Ok(())
    }

    /// Showing a screen to another player is a permission.
    fn may_show_to_others(&mut self) -> Result<(), ScriptError> {
        let permission = scripts::show_screens_permission();
        let now = self.runner.world.world_tick();
        self.runner
            .caller
            .check_and_remember(
                &mut self.runner.queue.permissions,
                &permission.asked(),
                &permission.typed(),
                now,
            )
            .map_err(|refusal| {
                error(
                    ErrorKind::Permission,
                    format!("{refusal} ({})", permission.id),
                )
            })
    }

    /// The shared function of `owner`'s that a button of a screen for somebody else runs, as it is now.
    fn shared_of_ones_own(
        &self,
        owner: Owner,
        action: &str,
        function: Option<(String, u64)>,
    ) -> Result<Bound, ScriptError> {
        let not_one = || {
            error(
                ErrorKind::Value,
                format!(
                    "a screen for somebody else runs only your own shared functions: the one for {action:?} is not one"
                ),
            )
        };
        let (name, serial) = function.ok_or_else(not_one)?;
        let functions = &self.runner.queue.scripts.functions;
        let found = functions
            .the_one(&name, serial)
            .map_err(|refused| error(refused.kind(), refused.to_string()))?;
        if found.owner != owner {
            return Err(not_one());
        }
        let source = found.payload.0.clone();
        Ok(Bound::Shared {
            name,
            serial,
            source,
        })
    }

    /// Changes a screen of the caller's and sends it, or leaves it as it was and says why.
    fn change_screen(
        &mut self,
        id: FormId,
        change: impl FnOnce(&mut ScriptScreen) -> Result<(), ScriptError>,
    ) -> Result<ScriptValue, ScriptError> {
        self.count_a_screen_change()?;
        let owner = self.screen_owner();
        let now = self.runner.world.world_tick();
        let queue = &mut *self.runner.queue;
        let screen = queue.script_screens.open(&queue.forms, owner, id)?;
        // a screen in front of somebody else is changed only while that is still allowed
        if let Owner::Player(key) = owner
            && owner != Owner::Player(screen.viewer)
            && !queue
                .permissions
                .key_may(&key, &scripts::show_screens_permission().asked(), now)
        {
            return Err(error(
                ErrorKind::Permission,
                "you may not show screens to others any more",
            ));
        }
        let screen = queue.script_screens.0.get_mut(&id).ok_or_else(closed)?;
        let before = screen.clone();
        let sent = change(screen)
            .and_then(|()| screen.filled())
            .and_then(|filled| {
                let from = queue
                    .forms
                    .get(screen.client, id)
                    .and_then(|open| open.from.clone());
                queue
                    .forms
                    .update(screen.client, id, filled, from)
                    .map_err(|refused| error(ErrorKind::Value, refused.to_string()))
            });
        match sent {
            Ok(()) => {
                queue.screens_to_send.insert((screen.client, id));
                Ok(ScriptValue::None)
            }
            Err(why) => {
                *screen = before;
                Err(why)
            }
        }
    }

    /// Takes a screen of the caller's down. One that is gone already is left gone.
    fn close_screen(&mut self, id: FormId) {
        let owner = self.screen_owner();
        let queue = &mut *self.runner.queue;
        let Ok(screen) = queue.script_screens.open(&queue.forms, owner, id) else {
            return;
        };
        let client = screen.client;
        queue.forms.close(client, id);
        queue.script_screens.0.remove(&id);
        send_screen_closed(self.runner.world, client, id);
    }
}

/// A press of a button of a script's screen that has been taken as the player's.
pub(super) fn press(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    (client, id): (ClientId, FormId),
    action: &str,
) {
    let Some(screen) = queue.script_screens.0.get(&id) else {
        return;
    };
    let Some(bound) = screen.actions.get(action) else {
        return;
    };
    if screen.owner != Owner::Player(screen.viewer) {
        let (owner, bound) = (screen.owner, bound.clone());
        press_of_another(registry, queue, world, tick, (client, id), (owner, bound));
        refresh_lines(registry, queue, world);
        send_pending(queue, world);
        return;
    }
    // the presser's own function, in their own session, as if they had typed the call
    let Some(actor) = actor_of(world, client) else {
        return;
    };
    let caller = Caller {
        actor,
        client: Some(client),
        console: &mut Vec::new(),
        acting: Vec::new(),
    };
    // (an action is a name: letters, digits and `_`, which need no escaping)
    let line = format!(">_screen_press({}, '{action}')", id.get());
    if let Err(failure) = run_line(registry, queue, world, tick, caller, &line) {
        world.reply(client, &format!("that button did not work: {failure}"));
    }
}

/// A press of a button of a screen somebody else showed: the owner's shared function runs as if the owner had typed it, cut
/// to its mark, with `get_calling_player()` the presser (`screens-spec.md` 5.2).
fn press_of_another(
    registry: &Registry,
    queue: &mut Queue,
    world: &mut ServerWorld,
    tick: Tick,
    (client, id): (ClientId, FormId),
    (owner, bound): (Owner, Bound),
) {
    let Bound::Shared {
        name,
        serial,
        source,
    } = bound
    else {
        return;
    };
    let Some(presser) = actor_of(world, client) else {
        return;
    };
    let Actor::Player {
        key: presser_key, ..
    } = &presser
    else {
        return;
    };
    let presser_key = *presser_key;
    let now = world.world_tick();
    let (actor, owner_client, owner_key) = match owner {
        Owner::Console => (Actor::Console, None, None),
        Owner::Player(key) => {
            let connected = perm_words::client_of(world, &key);
            let Some((actor, owner_client)) =
                connected.and_then(|owner| Some((actor_of(world, owner)?, owner)))
            else {
                return;
            };
            (actor, Some(owner_client), Some(key))
        }
    };
    // what was so when the screen was shown has to be so still
    let permitted = owner_key.is_none_or(|key| {
        [
            scripts::show_screens_permission(),
            scripts::run_permission(),
        ]
        .iter()
        .all(|permission| queue.permissions.key_may(&key, &permission.asked(), now))
    });
    let unchanged = (queue.scripts.functions.the_one(&name, serial))
        .is_ok_and(|function| function.owner == owner && function.payload.0 == source);
    if !permitted || !unchanged {
        let why = if unchanged {
            "its owner may not show screens to others any more"
        } else {
            "its function has changed since the screen was shown"
        };
        queue.forms.close(client, id);
        queue.script_screens.0.remove(&id);
        send_screen_closed(world, client, id);
        world.reply(client, &format!("that button did not work: {why}"));
        if let Some(owner_client) = owner_client {
            world.reply(owner_client, &format!("your screen was closed: {why}"));
        }
        return;
    }
    let powers = (queue.permissions.function_powers())
        .of(&name, owner, &source)
        .cloned();
    // Code that has no mark may be anyone's who could write the function before the screen was shown: it reads nothing as
    // its owner's own.
    let marked = powers
        .as_ref()
        .is_some_and(|powers| powers.ceiling.is_some());
    let reads_as = owner_key.filter(|_| marked);
    // every press is in the log of calls, marked or not
    queue.permissions.marked_call(&name, owner, &presser, now);
    let press = Press {
        presser: presser_key,
        client,
        screen: id,
    };
    let acting = Acting::of_a_press(name.clone(), owner, powers, press);
    let code = format!("{source}\n{name}(_Screen(*_screen_pressed()))");
    let mut said = Vec::new();
    let mut runner = CommandRunner {
        registry,
        queue,
        world,
        tick,
        caller: Caller {
            actor,
            client: owner_client,
            console: &mut said,
            acting: Vec::new(),
        },
        shown: None,
        line_is_code: false,
        spent: Spent::default(),
    };
    let mut running = RunningCode {
        runner: &mut runner,
        me: reads_as,
        before: None,
    };
    let failure = match running.run_in_a_new_session(acting, &code, Vec::new()) {
        Ok((Ok(()), _)) => None,
        Ok((Err(failure), _)) => Some(failure_words(&failure)),
        Err(error) => Some(error.message),
    };
    if let Some(failure) = failure {
        world.reply(client, "that button did not work");
        if let Some(owner_client) = owner_client {
            let said = format!("the button that runs {name} failed: {failure}");
            world.reply(owner_client, &said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_too_long_for_the_line_keeps_what_reaches_another_player_and_says_how_much_it_leaves_out()
     {
        let mut used: Vec<(bool, String)> = (0..100)
            .map(|number| (false, format!("/command_{number:03}")))
            .collect();
        used.push((true, "/tp on another player".to_owned()));
        let line = line_of("Alex", true, used);
        assert!(line.len() <= MAXIMUM_SENDER_LINE, "{}", line.len());
        assert!(
            line.starts_with(
                "From Alex. Its buttons may use: /tp on another player, /command_000, "
            ),
            "{line}"
        );
        let shown = line.matches("/command_").count();
        assert!(
            line.ends_with(&format!(" and {} more", 100 - shown)),
            "{line}"
        );
    }

    #[test]
    fn a_screen_with_no_buttons_says_only_whose_it_is() {
        assert_eq!(line_of("Alex", false, Vec::new()), "From Alex.");
    }
}
