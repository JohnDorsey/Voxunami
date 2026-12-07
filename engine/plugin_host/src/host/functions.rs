//! What a line of code does with shared functions that needs a run of code: making one, changing one, and calling one
//! (`docs/specs/scripting-functions-review.md` F1, F2 and F11). A call is a run in a session of its own, with nothing of its
//! owner's or its caller's in it, on an interpreter of its own, and paid for out of the line that called it.

use script_host::{
    ErrorKind, FailureKind, Kept, KeptValue, RunSettings, ScriptCall, ScriptEngine, ScriptError,
    ScriptFailure, ScriptLimits, ScriptValue, Unkept,
};

use line_language::{Call, CommandValue};

use super::{CommandRunner, Fault, HELP_PACK, RunningCode, typed};
use crate::command::Arguments;
use crate::permission::Actor;
use crate::script_functions::{
    self, CALL, CREATE, MAXIMUM_CALLS_PER_LINE, MAXIMUM_DEPTH, UPDATE, data_of, name_of, serial_of,
    wrong,
};
use crate::scripts::{self, Owner};
use crate::shared_functions::FunctionSource;
use crate::shared_store::{Asker, Refused, Verb};

/// The names a function's arguments and what it gave are held under in the session that runs it.
const ARGUMENTS: &str = "_arguments";
const RESULT: &str = "_result";

fn refused(refused: Refused) -> ScriptError {
    ScriptError::new(refused.kind(), refused.to_string())
}

/// What went wrong in a run of a function, in words.
fn failure_words(failure: &ScriptFailure) -> String {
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
        let now = self.runner.world.world_tick();
        let asker =
            crate::shared_command::asker(&self.runner.queue.permissions, &self.runner.caller.actor);
        let answered = {
            let world = &*self.runner.world;
            script_functions::answer(
                &mut self.runner.queue.scripts.functions,
                &asker,
                call,
                now,
                &|owner| scripts::owner_handle(owner, world),
            )
        };
        if let Some(answered) = answered {
            return answered;
        }
        match call.function.as_str() {
            CREATE => self.make_a_shared_function(call, &asker, now),
            UPDATE => self.change_a_shared_function(call, &asker, now),
            CALL => self.call_a_shared_function(call, &asker, now),
            _ => Err(wrong(call)),
        }
    }

    /// The definition of `name` that the session of the line, as it was when the line began, saved on a line of its own.
    fn the_definition_of(&self, name: &str) -> Result<String, ScriptError> {
        let Some(before) = &self.before else {
            return Err(ScriptError::new(
                ErrorKind::Permission,
                "a shared function cannot make or change shared functions",
            ));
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
        self.stands_on_its_own(&name, &source)?;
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
        functions
            .the_one(&name, serial)
            .map_err(refused)?
            .require(&name, asker, Verb::Write, now)
            .map_err(refused)?;
        let source = self.the_definition_of(&name)?;
        self.stands_on_its_own(&name, &source)?;
        self.runner
            .queue
            .scripts
            .functions
            .write_with(
                asker,
                &name,
                serial,
                Verb::Write,
                FunctionSource(source),
                now,
            )
            .map_err(refused)?;
        Ok(ScriptValue::None)
    }

    /// Runs a definition alone, to see that it can be made without the names of its owner's session.
    fn stands_on_its_own(&mut self, name: &str, source: &str) -> Result<(), ScriptError> {
        let (outcome, _) = self.run_in_a_new_session(name, source, Vec::new(), false)?;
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
        let source = script_functions::may_call(
            &self.runner.queue.scripts.functions,
            asker,
            name,
            serial,
            now,
        )?;
        if self.depth >= MAXIMUM_DEPTH {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("shared functions may call each other at most {MAXIMUM_DEPTH} deep"),
            ));
        }
        if self.functions_called >= MAXIMUM_CALLS_PER_LINE {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("a line may call shared functions at most {MAXIMUM_CALLS_PER_LINE} times"),
            ));
        }
        self.functions_called += 1;
        let mut code = format!("{source}\n{RESULT} = {name}(*{ARGUMENTS})");
        if says_what_it_gives {
            code.push_str(&format!("\nif {RESULT} is not None:\n    print({RESULT})"));
        }
        let inputs = vec![(ARGUMENTS.to_owned(), arguments.clone())];
        let (outcome, session) = self.run_in_a_new_session(name, &code, inputs, true)?;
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
    /// its own, for the one who runs this line. Its steps come out of what the line may spend on functions. The first of
    /// the answer is the run's own failure, if it failed; the error is why none could be started.
    fn run_in_a_new_session(
        &mut self,
        name: &str,
        code: &str,
        inputs: Vec<(String, KeptValue)>,
        is_a_call: bool,
    ) -> Result<(Result<(), ScriptFailure>, script_host::ScriptSession), ScriptError> {
        let allowed = ScriptLimits::default().steps_per_run;
        let steps_left = allowed.saturating_sub(self.function_steps);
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
        let scripts = &mut self.runner.queue.scripts;
        let mut session = scripts.new_session(limits);
        let settings = RunSettings {
            random_seed: scripts.seed_for_function(&owner, now, name, self.functions_called),
            value_through: None,
            inputs,
        };
        let mut engine = ScriptEngine::new();
        let mut running = RunningCode {
            runner: &mut *self.runner,
            me: self.me,
            commands_called: self.commands_called,
            before: None,
            depth: self.depth + u32::from(is_a_call),
            functions_called: self.functions_called,
            function_steps: self.function_steps,
        };
        let outcome = engine.run(&mut session, code, &settings, &mut running);
        self.commands_called = running.commands_called;
        self.functions_called = running.functions_called;
        self.function_steps = running.function_steps.saturating_add(outcome.steps);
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
        let replies = crate::shared_command::run(
            &mut self.queue.scripts.functions,
            &self.queue.permissions,
            &self.caller.actor,
            &arguments,
            self.world,
        )?;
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
            commands_called: 0,
            before: None,
            depth: 0,
            functions_called: 0,
            function_steps: 0,
        };
        running
            .call_function(name, serial, &words, &asker, now, true)
            .map(|given| command_value_of(&given))
            .map_err(|error| Fault::from(error.message))
    }
}
