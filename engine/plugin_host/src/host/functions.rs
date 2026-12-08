//! What a line of code does with shared functions that needs a run of code: making one, changing one, and calling one
//! (`docs/specs/scripting-functions-review.md` F1, F2, F7 to F9 and F11). A call is a run in a session of its own, with
//! nothing of its owner's or its caller's in it, on an interpreter of its own, and paid for out of the line that called
//! it. While it runs it is [`Acting`] for the caller, which is what a mark and the limits on every function are about.

use script_host::{
    ErrorKind, FailureKind, Kept, KeptValue, RunSettings, ScriptCall, ScriptEngine, ScriptError,
    ScriptFailure, ScriptLimits, ScriptValue, Unkept,
};

use line_language::{Call, CommandValue};
use protocol::{ClientId, PlayerKey};

use super::{CommandRunner, Fault, HELP_PACK, RunningCode, all_nodes, typed};
use crate::command::{Arguments, Asked, CommandClass};
use crate::forms::FormId;
use crate::function_powers::Powers;
use crate::permission::{Actor, Permissions};
use crate::script_functions::{
    self, CALL, CREATE, DELETE, MAXIMUM_CALLS_PER_LINE, MAXIMUM_DEPTH, UPDATE, data_of, name_of,
    serial_of, wrong,
};
use crate::script_sharing::Lent;
use crate::scripts::{self, Owner};
use crate::shared_functions::FunctionSource;
use crate::shared_store::{Asker, Refused, Verb};

/// The names a function's arguments and what it gave are held under in the session that runs it.
const ARGUMENTS: &str = "_arguments";
const RESULT: &str = "_result";

/// The press of a button that a function runs for (`screens-spec.md` 5.2): it runs as the screen's owner, cut to its mark,
/// and only who it names to its code and hears it is the one who pressed.
#[derive(Debug)]
pub(super) struct Press {
    pub(super) presser: PlayerKey,
    pub(super) client: ClientId,
    /// The screen the button is on, the only one the run may touch.
    pub(super) screen: FormId,
}

/// A shared function that is running for the one whose line it is. It is who a check is about (F8, F9): the caller stays
/// who commands act on.
#[derive(Debug)]
pub(super) struct Acting {
    function: String,
    owner: Owner,
    /// What its owner gave it: a mark, with which it runs with the owner's power instead of the caller's, and loans.
    powers: Option<Powers>,
    /// Set for a function a button runs, whose "one whose line it is" is its owner.
    press: Option<Press>,
}

impl Acting {
    /// A function run by a press of a button of its owner's screen.
    pub(super) fn of_a_press(
        function: String,
        owner: Owner,
        powers: Option<Powers>,
        press: Press,
    ) -> Self {
        Self {
            function,
            owner,
            powers,
            press: Some(press),
        }
    }

    pub(super) fn press(&self) -> Option<&Press> {
        self.press.as_ref()
    }

    /// What this function was lent, if anything, with its owner as the store of variables sees them now.
    pub(super) fn lent(&self, permissions: &Permissions) -> Option<Lent<'_>> {
        let loans = &self.powers.as_ref()?.loans;
        (!loans.is_empty()).then(|| Lent {
            lender: crate::shared_command::asker_of(permissions, self.owner),
            loans,
        })
    }

    /// What this function may of what is asked, where that is not simply what its caller may: `None` leaves it to the
    /// caller's own rights.
    pub(super) fn check(
        &self,
        permissions: &Permissions,
        caller: &Actor,
        asked: &Asked,
        now: u64,
    ) -> Option<Result<(), String>> {
        if asked.class == CommandClass::Permission {
            return Some(Err(
                "a shared function may not change who may do what".to_owned()
            ));
        }
        let mark = self
            .powers
            .as_ref()
            .filter(|powers| powers.ceiling.is_some());
        let Some(mark) = mark else {
            // (nothing of anyone's is used by a button that was not given it)
            return self.press.as_ref().map(|_| {
                Err(format!(
                    "{} has no mark, so a button that runs it may use no command",
                    self.function
                ))
            });
        };
        // a ban holds whatever anyone's mark says
        if let Some(reason) = permissions.banned(caller, asked, now) {
            return Some(Err(reason));
        }
        if !mark.covers(asked) {
            return Some(Err(format!(
                "the mark of {} does not cover it",
                self.function
            )));
        }
        let owner_may = match self.owner {
            Owner::Console => true,
            Owner::Player(key) => permissions.key_may(&key, asked, now),
        };
        Some(if owner_may {
            Ok(())
        } else {
            Err(format!("the owner of {} may not use it", self.function))
        })
    }
}

/// What a line has used of what is bounded for a line, however the code that uses it was reached.
#[derive(Debug, Default)]
pub(super) struct Spent {
    pub(super) commands_called: u32,
    functions_called: u32,
    function_steps: u64,
    pub(super) screen_changes: u32,
}

fn not_from_a_button() -> ScriptError {
    ScriptError::new(
        ErrorKind::Permission,
        "a function run by a button calls no other shared function, nor reads any",
    )
}

/// A function cannot make, change or delete shared functions.
fn not_from_a_function() -> ScriptError {
    ScriptError::new(
        ErrorKind::Permission,
        "a shared function cannot make or change shared functions",
    )
}

fn refused(refused: Refused) -> ScriptError {
    ScriptError::new(refused.kind(), refused.to_string())
}

/// What went wrong in a run of a function, in words.
pub(super) fn failure_words(failure: &ScriptFailure) -> String {
    match failure.kind {
        FailureKind::OutOfSteps => "ran out of steps".to_owned(),
        FailureKind::OutOfMemory => "used more memory than a session may hold".to_owned(),
        FailureKind::TooManyGameRequests => "asked the server too often".to_owned(),
        FailureKind::TooMuchCopied => "copied too much between itself and the server".to_owned(),
        FailureKind::Syntax | FailureKind::Raised | FailureKind::InterpreterLost => {
            failure.message.clone()
        }
    }
}

impl RunningCode<'_, '_> {
    /// A call of `server.shared_functions` or of a function it gave, as the one the script runs as.
    pub(super) fn shared_functions(
        &mut self,
        call: &ScriptCall,
    ) -> Result<ScriptValue, ScriptError> {
        if self.runner.caller.pressed().is_some() {
            return Err(not_from_a_button());
        }
        let now = self.runner.world.world_tick();
        let asker =
            crate::shared_command::asker(&self.runner.queue.permissions, &self.runner.caller.actor);
        if call.function == DELETE && !self.runner.caller.acting.is_empty() {
            return Err(not_from_a_function());
        }
        let answered = {
            let world = &*self.runner.world;
            let powers = self.runner.queue.permissions.function_powers();
            script_functions::answer(
                &mut self.runner.queue.scripts.functions,
                &asker,
                call,
                now,
                &|owner| scripts::owner_handle(owner, world),
                &|name, owner, source| {
                    (powers.of(name, owner, source)).is_some_and(|powers| powers.ceiling.is_some())
                },
            )
        };
        if let Some(answered) = answered {
            if call.function == DELETE && answered.is_ok() {
                self.lose_the_function(call, now)?;
            }
            return answered;
        }
        match call.function.as_str() {
            CREATE => self.make_a_shared_function(call, &asker, now),
            UPDATE => self.change_a_shared_function(call, &asker, now),
            CALL => self.call_a_shared_function(call, &asker, now),
            _ => Err(wrong(call)),
        }
    }

    /// A function was deleted: what the server held of it by its name goes with it.
    fn lose_the_function(&mut self, call: &ScriptCall, now: u64) -> Result<(), ScriptError> {
        let Some(wanted) = data_of(call)?.first().copied() else {
            return Err(wrong(call));
        };
        let name = name_of(wanted)?;
        self.runner.queue.permissions.forget_calls(&name);
        self.take_everything_from(&name, "the function was deleted", now);
        Ok(())
    }

    /// Takes a function's mark and loans away, if it has any, and says so if that could not be written down.
    fn take_everything_from(&mut self, name: &str, why: &str, now: u64) {
        let lost = self.runner.queue.permissions.lose_function_powers(
            now,
            &self.runner.caller.actor,
            name,
            why,
        );
        if let Err(ending) = lost {
            let said = format!("{name} lost its mark and loans{ending}");
            self.runner.caller.tell(self.runner.world, &said);
        }
    }

    /// The definition of `name` that the session of the line, as it was when the line began, saved on a line of its own.
    fn the_definition_of(&self, name: &str) -> Result<String, ScriptError> {
        let Some(before) = &self.before else {
            return Err(not_from_a_function());
        };
        let prefix = format!("def {name}(");
        before
            .entries()
            .iter()
            .find_map(|entry| match &entry.kept {
                Kept::Statement(source) if entry.name == name && source.starts_with(&prefix) => {
                    Some(source.clone())
                }
                _ => None,
            })
            .ok_or_else(|| {
                ScriptError::new(
                    ErrorKind::Value,
                    format!(
                        "there is no definition of '{name}' to share: define it with def on a line of its own first"
                    ),
                )
            })
    }

    fn make_a_shared_function(
        &mut self,
        call: &ScriptCall,
        asker: &Asker,
        now: u64,
    ) -> Result<ScriptValue, ScriptError> {
        let data = data_of(call)?;
        let [wanted] = data.as_slice() else {
            return Err(wrong(call));
        };
        let name = name_of(wanted)?;
        let source = self.the_definition_of(&name)?;
        self.runner
            .queue
            .scripts
            .functions
            .usable()
            .map_err(refused)?;
        let create = scripts::create_shared_functions_permission();
        self.runner
            .caller
            .check_and_remember(
                &mut self.runner.queue.permissions,
                &create.asked(),
                &create.typed(),
                now,
            )
            .map_err(|refusal| {
                let reason = self
                    .runner
                    .caller
                    .check(&self.runner.queue.permissions, &create.asked(), now)
                    .err()
                    .unwrap_or(refusal);
                ScriptError::new(
                    ErrorKind::Permission,
                    format!(
                        "you may not create shared functions: {reason} ({})",
                        create.id
                    ),
                )
            })?;
        self.stands_on_its_own(&name, asker.owner, &source)?;
        let serial = self
            .runner
            .queue
            .scripts
            .functions
            .create(asker, &name, FunctionSource(source))
            .map_err(refused)?;
        let world = &*self.runner.world;
        Ok(script_functions::found(
            &name,
            serial,
            asker.owner,
            &|owner| scripts::owner_handle(owner, world),
        ))
    }

    fn change_a_shared_function(
        &mut self,
        call: &ScriptCall,
        asker: &Asker,
        now: u64,
    ) -> Result<ScriptValue, ScriptError> {
        let data = data_of(call)?;
        let [wanted, number] = data.as_slice() else {
            return Err(wrong(call));
        };
        let (name, serial) = (name_of(wanted)?, serial_of(number, call)?);
        self.runner
            .queue
            .scripts
            .functions
            .usable()
            .map_err(refused)?;
        // (refused before anything is run for one who may not)
        let functions = &self.runner.queue.scripts.functions;
        let function = functions.the_one(&name, serial).map_err(refused)?;
        function
            .require(&name, asker, Verb::Write, now)
            .map_err(refused)?;
        let owner = function.owner;
        let given = self
            .runner
            .queue
            .permissions
            .function_powers()
            .of(&name, owner, &function.payload.0)
            .is_some();
        let source = self.the_definition_of(&name)?;
        self.stands_on_its_own(&name, owner, &source)?;
        self.runner
            .queue
            .scripts
            .functions
            .write_with(
                asker,
                &name,
                serial,
                Verb::Write,
                FunctionSource(source.clone()),
                now,
            )
            .map_err(refused)?;
        // anyone's edit but the owner's takes the mark and the loans away; the owner's own carries them to the new source (F7)
        if asker.owner != owner {
            self.take_everything_from(&name, "one who is not its owner changed it", now);
        } else if given {
            let kept = self.runner.queue.permissions.change_function_powers(
                now,
                &self.runner.caller.actor,
                &format!("changed shared function {name}, which keeps its mark and loans"),
                |powers| powers.tie_to(&name, &source),
            );
            if let Err(ending) = kept {
                let said = format!("{name} is changed{ending}");
                self.runner.caller.tell(self.runner.world, &said);
            }
        }
        Ok(ScriptValue::None)
    }

    /// Runs a definition alone, to see that it can be made without the names of its owner's session.
    fn stands_on_its_own(
        &mut self,
        name: &str,
        owner: Owner,
        source: &str,
    ) -> Result<(), ScriptError> {
        let acting = Acting {
            function: name.to_owned(),
            owner,
            powers: None,
            press: None,
        };
        let (outcome, _) = self.run_in_a_new_session(acting, source, Vec::new())?;
        match outcome {
            Ok(_) => Ok(()),
            Err(failure) => Err(ScriptError::new(
                ErrorKind::Value,
                format!(
                    "{name} cannot stand on its own: {}",
                    failure_words(&failure)
                ),
            )),
        }
    }

    fn call_a_shared_function(
        &mut self,
        call: &ScriptCall,
        asker: &Asker,
        now: u64,
    ) -> Result<ScriptValue, ScriptError> {
        let data = data_of(call)?;
        let [wanted, number, arguments] = data.as_slice() else {
            return Err(wrong(call));
        };
        let (name, serial) = (name_of(wanted)?, serial_of(number, call)?);
        if !matches!(arguments, KeptValue::List(_)) {
            return Err(wrong(call));
        }
        self.call_function(&name, serial, arguments, asker, now, false)
            .map(ScriptValue::Data)
    }

    /// Calls a function with a list of arguments, as the one who runs this line. With `says_what_it_gives` the run prints
    /// what the function gives, if it gives anything.
    pub(super) fn call_function(
        &mut self,
        name: &str,
        serial: u64,
        arguments: &KeptValue,
        asker: &Asker,
        now: u64,
        says_what_it_gives: bool,
    ) -> Result<KeptValue, ScriptError> {
        self.runner
            .queue
            .scripts
            .functions
            .usable()
            .map_err(refused)?;
        let function = self
            .runner
            .queue
            .scripts
            .functions
            .the_one(name, serial)
            .map_err(refused)?;
        let (owner, source) = (function.owner, function.payload.0.clone());
        if self.runner.caller.pressed().is_some() {
            return Err(not_from_a_button());
        }
        // a function hands what it runs with to no stranger's code (F9)
        if let Some(running) = self.runner.caller.acting.last()
            && running.owner != owner
        {
            return Err(ScriptError::new(
                ErrorKind::Permission,
                format!(
                    "{} may not call {name}: a function calls only functions of its own owner",
                    running.function
                ),
            ));
        }
        let powers = self
            .runner
            .queue
            .permissions
            .function_powers()
            .of(name, owner, &source)
            .cloned();
        let marked = powers
            .as_ref()
            .is_some_and(|powers| powers.ceiling.is_some());
        script_functions::may_call(
            &self.runner.queue.scripts.functions,
            asker,
            name,
            serial,
            marked,
            now,
        )?;
        if self.runner.caller.acting.len() >= MAXIMUM_DEPTH as usize {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("shared functions may call each other at most {MAXIMUM_DEPTH} deep"),
            ));
        }
        if self.runner.spent.functions_called >= MAXIMUM_CALLS_PER_LINE {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("a line may call shared functions at most {MAXIMUM_CALLS_PER_LINE} times"),
            ));
        }
        self.runner.spent.functions_called += 1;
        if marked {
            self.runner
                .queue
                .permissions
                .marked_call(name, owner, &self.runner.caller.actor, now);
        }
        let mut code = format!("{source}\n{RESULT} = {name}(*{ARGUMENTS})");
        if says_what_it_gives {
            code.push_str(&format!("\nif {RESULT} is not None:\n    print({RESULT})"));
        }
        let inputs = vec![(ARGUMENTS.to_owned(), arguments.clone())];
        let acting = Acting {
            function: name.to_owned(),
            owner,
            powers,
            press: None,
        };
        let (outcome, session) = self.run_in_a_new_session(acting, &code, inputs)?;
        if let Err(failure) = outcome {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("shared function {name} failed: {}", failure_words(&failure)),
            ));
        }
        let given = session
            .kept()
            .entries()
            .iter()
            .find(|entry| entry.name == RESULT);
        match given.map(|entry| &entry.kept) {
            Some(Kept::Value(value)) => Ok(value.clone()),
            Some(Kept::NotKept(why)) => Err(ScriptError::new(
                ErrorKind::Runtime,
                format!(
                    "shared function {name} gave back something that is not plain data or a player, ship, planet or level ({})",
                    match why {
                        Unkept::TooLarge => "it is too large".to_owned(),
                        Unkept::Kind(kind) => format!("a {kind}"),
                    }
                ),
            )),
            _ => Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("shared function {name} gave back nothing"),
            )),
        }
    }

    /// Runs `code` in a session that holds only what every session starts with and what it is handed, on an interpreter of
    /// its own, for the one who runs this line, with `acting` for what it may do. Its steps come out of what the line may
    /// spend on functions. The first of the answer is the run's own failure, if it failed; the error is why none could be
    /// started.
    pub(super) fn run_in_a_new_session(
        &mut self,
        acting: Acting,
        code: &str,
        inputs: Vec<(String, KeptValue)>,
    ) -> Result<(Result<(), ScriptFailure>, script_host::ScriptSession), ScriptError> {
        let allowed = ScriptLimits::default().steps_per_run;
        let steps_left = allowed.saturating_sub(self.runner.spent.function_steps);
        if steps_left == 0 {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("a line may spend at most {allowed} steps in shared functions"),
            ));
        }
        let limits = ScriptLimits {
            steps_per_run: steps_left,
            ..ScriptLimits::default()
        };
        let now = self.runner.world.world_tick();
        let owner = match self.me {
            Some(key) => Owner::Player(key),
            None => Owner::Console,
        };
        let call = self.runner.spent.functions_called;
        let scripts = &mut self.runner.queue.scripts;
        let mut session = scripts.new_session(limits);
        // (what has more power than its caller turns none of the caller's text into code)
        if acting.powers.is_some() || acting.press.is_some() {
            session = session.without_runtime_compilation();
        }
        let settings = RunSettings {
            random_seed: scripts.seed_for_function(&owner, now, &acting.function, call),
            value_through: None,
            inputs,
        };
        let mut engine = ScriptEngine::new();
        self.runner.caller.acting.push(acting);
        let mut running = RunningCode {
            runner: &mut *self.runner,
            me: self.me,
            before: None,
        };
        let outcome = engine.run(&mut session, code, &settings, &mut running);
        self.runner.caller.acting.pop();
        self.runner.spent.function_steps = self
            .runner
            .spent
            .function_steps
            .saturating_add(outcome.steps);
        Ok((outcome.result.map(|_| ()), session))
    }
}

/// What a function gave, as the language of lines holds it: plain data of the kinds that language has.
fn command_value_of(value: &KeptValue) -> CommandValue {
    match value {
        KeptValue::Boolean(value) => CommandValue::Bool(*value),
        KeptValue::Integer(value) => CommandValue::Integer(*value),
        KeptValue::Float(bits) => CommandValue::Float(f64::from_bits(*bits)),
        KeptValue::Text(value) => CommandValue::Text(value.clone()),
        KeptValue::List(items) | KeptValue::Tuple(items) => {
            CommandValue::List(items.iter().map(command_value_of).collect())
        }
        // (nothing else a line holds: what the function printed is how a typed line is told)
        _ => CommandValue::None,
    }
}

impl CommandRunner<'_> {
    /// `/shared_function`: who may do what with the functions scripts share, and `call`.
    pub(super) fn shared_function_command(&mut self, call: &Call) -> Result<CommandValue, Fault> {
        let spec = crate::shared_command::function_spec();
        let arguments = spec
            .parse_items(&call.items)
            .map_err(Fault::bad_arguments)?;
        let subcommand = arguments.subcommand();
        let asked = spec.asked(HELP_PACK, subcommand);
        let now = self.world.world_tick();
        self.caller
            .check_and_remember(
                &mut self.queue.permissions,
                &asked,
                &typed(&spec, subcommand),
                now,
            )
            .map_err(Fault::not_permitted)?;
        if subcommand == ["call"] {
            return self.call_by_command(&arguments, now);
        }
        let scripts = &mut self.queue.scripts;
        let replies = if matches!(
            subcommand,
            ["mark" | "unmark" | "lend" | "take_back" | "calls"]
        ) {
            crate::shared_command::run_powers(
                (&scripts.functions, &scripts.shared),
                &mut self.queue.permissions,
                &self.caller.actor,
                &arguments,
                &all_nodes(self.registry),
                self.world,
            )?
        } else {
            let mut replies = crate::shared_command::run(
                &mut scripts.functions,
                &self.queue.permissions,
                &self.caller.actor,
                &arguments,
                self.world,
            )?;
            if subcommand == ["rules"] {
                let given = crate::shared_command::powers_said(
                    &scripts.functions,
                    &scripts.shared,
                    &self.queue.permissions,
                    arguments.word(0),
                );
                let after_whose = 1.min(replies.len());
                replies.splice(after_whose..after_whose, given);
            }
            replies
        };
        for reply in replies {
            self.caller.tell(self.world, &reply);
        }
        Ok(CommandValue::None)
    }

    /// `/shared_function call NAME WORDS...`: the function is given the words, as text, and the caller hears what it prints
    /// and what it gives.
    fn call_by_command(
        &mut self,
        arguments: &Arguments<'_>,
        now: u64,
    ) -> Result<CommandValue, Fault> {
        let name = arguments.word(0);
        let words = KeptValue::List(
            arguments
                .rest(1)
                .iter()
                .map(|word| KeptValue::Text((*word).to_owned()))
                .collect(),
        );
        let asker = crate::shared_command::asker(&self.queue.permissions, &self.caller.actor);
        let (serial, _) = self
            .queue
            .scripts
            .functions
            .find(name)
            .map_err(|refused| Fault::from(refused.to_string()))?;
        let me = match &self.caller.actor {
            Actor::Player { key, .. } => Some(*key),
            Actor::Console => None,
        };
        let mut running = RunningCode {
            runner: self,
            me,
            before: None,
        };
        running
            .call_function(name, serial, &words, &asker, now, true)
            .map(|given| command_value_of(&given))
            .map_err(|error| Fault::from(error.message))
    }
}
