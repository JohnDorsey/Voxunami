//! The interpreter's thread, the sessions it runs, and the loop that answers a script's questions.

use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
};

use monty::{MontyRepl, ReplFunctionCall, ReplProgress};
use monty_types::{
    CompileOptions, DateTimeSource, ExcType, ExtFunctionResult, MontyException, NameLookupResult,
    OsPolicy, PrintWriter, ProcessTime, RandomSeed, RandomStart, ResourceLimits, ResourceTracker,
    SandboxTimeZone, SleepMode,
};

use crate::{
    value::{ObjectId, Refusal, ScriptValue, from_monty, id_of},
    world::{ErrorKind, ScriptCall, ScriptError, ScriptWorld},
};

/// The stack the interpreter runs on. A few lines of script (`==` of nested dictionaries, `repr` of a deep list) recurse
/// natively inside the interpreter: 2.1 MiB in a release build and 9.3 MiB in a debug build on Windows, measured on the
/// fork, which overflows the 2 MiB a thread gets by default and aborts the whole process. 16 MiB covers everything measured.
pub const INTERPRETER_STACK_BYTES: usize = 16 * 1024 * 1024;

/// The deepest recursion a script may be given, whatever its limits say. The interpreter recurses natively through nested
/// values (`==`, `repr`, hashing, returning a value), and the recursion limit is what stops that, so this number and
/// [`INTERPRETER_STACK_BYTES`] belong together: measured on 2026-12-01 with the limit at 1,000, a debug build needs up to
/// 9.3 MiB and an optimized one under 1 MiB; with the limit at 100,000 a 20,000-deep value overflowed even 16 MiB.
pub const MAXIMUM_RECURSION_DEPTH: usize = 1_000;

/// The modules a script may not import, as if they did not exist (`scripting-data-review.md` D8). `re` cannot be
/// interrupted by the step budget; the others have nothing in a game to reach, and a game has no calendar (`server.ticks`
/// is its time).
pub const DENIED_MODULES: [&str; 8] = [
    "re", "os", "pathlib", "asyncio", "csv", "tomllib", "time", "datetime",
];

/// What one script run may use up. A script that reaches a limit stops at the same instruction on every machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptLimits {
    /// Interpreter steps in one run (a bytecode instruction, or one item of work in a long built-in call).
    pub steps_per_run: u64,
    /// What a session may hold, by the interpreter's own size model (not the allocator), so it stops at the same step
    /// everywhere.
    pub memory_bytes: usize,
    /// How deep functions may call one another, and how deep a value may nest where the interpreter walks it. Never more
    /// than [`MAXIMUM_RECURSION_DEPTH`].
    pub recursion_depth: usize,
    /// Questions a run may put to the game (every attribute read and call counts one).
    pub game_requests_per_run: u32,
    /// What a run may print.
    pub printed_bytes: usize,
}

impl Default for ScriptLimits {
    fn default() -> Self {
        Self {
            steps_per_run: 1_000_000,
            memory_bytes: 8 * 1024 * 1024,
            recursion_depth: MAXIMUM_RECURSION_DEPTH,
            game_requests_per_run: 2_000,
            printed_bytes: 16 * 1024,
        }
    }
}

/// What the game pins for one run, so that the same line gives the same result on every machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunSettings {
    /// Where an unseeded `random` generator starts, the first time the session draws. The game derives it from a secret
    /// the server keeps (never the world seed, which every client is sent), the owner's key and the tick; the interpreter
    /// stretches it with SHA-512, so it cannot be read back from the draws.
    pub random_seed: Vec<u8>,
}

/// Why a run ended without a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The text is not Python the interpreter accepts.
    Syntax,
    /// An exception the script raised, or the game refused, and nothing caught.
    Raised,
    /// The step budget ran out.
    OutOfSteps,
    /// The session's memory budget ran out.
    OutOfMemory,
    /// The run asked the game more than its allowance.
    TooManyGameRequests,
    /// The interpreter stopped without an answer. The session is empty again.
    InterpreterLost,
}

/// A run that ended with an error: what kind, and the last line Python would print (`ValueError: not a number`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptFailure {
    pub kind: FailureKind,
    pub message: String,
}

/// What a run gave, as the text a line shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Returned {
    /// `repr` of the value, as a Python prompt shows it.
    pub repr: String,
    /// `str` of the value: a text as it is, anything else as `repr`.
    pub text: String,
    pub is_none: bool,
    /// The value as plain data, when it is some (a number, a text, a list of these, a handle); `None` for what has no such
    /// form, such as a dictionary or a function.
    pub value: Option<ScriptValue>,
}

/// How one run ended.
#[derive(Clone, Debug, PartialEq)]
pub struct RunOutcome {
    /// What the script printed.
    pub printed: String,
    pub result: Result<Returned, ScriptFailure>,
    /// Interpreter steps the run took.
    pub steps: u64,
    /// Questions the run put to the game.
    pub game_requests: u32,
}

/// One player's (or one block's) interpreter state: its variables and definitions, kept between lines.
#[derive(Debug)]
pub struct ScriptSession {
    limits: ScriptLimits,
    repl: Option<Box<MontyRepl>>,
}

impl ScriptSession {
    pub fn new(limits: ScriptLimits) -> Self {
        let repl = fresh_repl(&limits);
        Self {
            limits,
            repl: Some(Box::new(repl)),
        }
    }

    pub fn limits(&self) -> &ScriptLimits {
        &self.limits
    }

    /// The interpreter's size model of what the session holds, in bytes. `None` when the interpreter was lost.
    pub fn memory_bytes(&self) -> Option<usize> {
        self.repl.as_ref().map(|repl| repl.model_bytes())
    }
}

fn fresh_repl(limits: &ScriptLimits) -> MontyRepl {
    let resource_limits = ResourceLimits {
        max_feed_steps: Some(limits.steps_per_run),
        max_model_memory: Some(limits.memory_bytes),
        max_recursion_depth: limits.recursion_depth.min(MAXIMUM_RECURSION_DEPTH),
        ..ResourceLimits::default()
    };
    MontyRepl::new(
        "script.py",
        ResourceTracker::new(resource_limits),
        CompileOptions::default(),
    )
}

/// The policy every run is under. Clocks and sleeps are pinned (the modules that read them are denied as well, so this is
/// the second wall), game objects are read-only, and the seed comes from the game.
fn pinned_policy(settings: &RunSettings) -> OsPolicy {
    OsPolicy {
        datetime: DateTimeSource::Fixed {
            unix_seconds: 0,
            microsecond: 0,
        },
        timezone: SandboxTimeZone::utc(),
        sleep: SleepMode::Zero,
        process_time: ProcessTime::Zero,
        random_start: RandomStart::Seed(RandomSeed::Bytes(settings.random_seed.clone())),
        denied_modules: DENIED_MODULES
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        host_objects_read_only: true,
    }
}

// --- the thread ---

enum Request {
    Global(String),
    Attribute(ObjectId, String),
    Call(ScriptCall),
}

type Answer = Result<Option<ScriptValue>, ScriptError>;

enum Event {
    Ask(Request),
    Finished(Box<Finished>),
}

struct Finished {
    repl: Option<Box<MontyRepl>>,
    outcome: RunOutcome,
}

struct Job {
    repl: Box<MontyRepl>,
    code: String,
    settings: RunSettings,
}

struct Worker {
    jobs: Sender<Job>,
    events: Receiver<Event>,
    answers: Sender<Answer>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Worker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Worker").finish_non_exhaustive()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Dropping the channels ends the thread's loop. It is not waited for: a script may be mid-run if the game panicked.
        drop(self.handle.take());
    }
}

/// The interpreter's thread and the way to run a line on it. One engine runs one line at a time.
#[derive(Debug, Default)]
pub struct ScriptEngine {
    worker: Option<Worker>,
}

impl ScriptEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs one line of Python in `session`, answering what it asks of the game from `world` on this thread.
    pub fn run(
        &mut self,
        session: &mut ScriptSession,
        code: &str,
        settings: &RunSettings,
        world: &mut dyn ScriptWorld,
    ) -> RunOutcome {
        let repl = session
            .repl
            .take()
            .unwrap_or_else(|| Box::new(fresh_repl(&session.limits)));
        let worker = self.worker.get_or_insert_with(|| {
            spawn_worker(
                session.limits.printed_bytes,
                session.limits.game_requests_per_run,
            )
        });
        let job = Job {
            repl,
            code: code.to_owned(),
            settings: settings.clone(),
        };
        if worker.jobs.send(job).is_err() {
            self.worker = None;
            return lost();
        }
        loop {
            match worker.events.recv() {
                Ok(Event::Ask(request)) => {
                    let reply = answer(world, request);
                    if worker.answers.send(reply).is_err() {
                        self.worker = None;
                        return lost();
                    }
                }
                Ok(Event::Finished(finished)) => {
                    session.repl = finished.repl;
                    return finished.outcome;
                }
                Err(_) => {
                    self.worker = None;
                    return lost();
                }
            }
        }
    }
}

fn lost() -> RunOutcome {
    RunOutcome {
        printed: String::new(),
        result: Err(ScriptFailure {
            kind: FailureKind::InterpreterLost,
            message: "the interpreter stopped; this session starts empty".to_owned(),
        }),
        steps: 0,
        game_requests: 0,
    }
}

fn answer(world: &mut dyn ScriptWorld, request: Request) -> Answer {
    match request {
        Request::Global(name) => world.global(&name),
        Request::Attribute(object, name) => world.attribute(object, &name),
        Request::Call(call) => world.call(call).map(Some),
    }
}

/// What the worker needs of the limits that are not the interpreter's own.
#[derive(Clone, Copy)]
struct Allowances {
    printed_bytes: usize,
    game_requests: u32,
}

fn spawn_worker(printed_bytes: usize, game_requests: u32) -> Worker {
    let allowances = Allowances {
        printed_bytes,
        game_requests,
    };
    let (jobs, job_receiver) = mpsc::channel::<Job>();
    let (event_sender, events) = mpsc::channel::<Event>();
    let (answers, answer_receiver) = mpsc::channel::<Answer>();
    let handle = thread::Builder::new()
        .name("script-interpreter".to_owned())
        .stack_size(INTERPRETER_STACK_BYTES)
        .spawn(move || {
            while let Ok(job) = job_receiver.recv() {
                let finished = execute(job, allowances, &event_sender, &answer_receiver);
                if event_sender
                    .send(Event::Finished(Box::new(finished)))
                    .is_err()
                {
                    break;
                }
            }
        })
        .expect("the operating system starts a thread");
    Worker {
        jobs,
        events,
        answers,
        handle: Some(handle),
    }
}

fn exception(error: ScriptError) -> MontyException {
    let kind = match error.kind {
        ErrorKind::Permission => ExcType::PermissionError,
        ErrorKind::Missing => ExcType::LookupError,
        ErrorKind::Value => ExcType::ValueError,
        ErrorKind::Type => ExcType::TypeError,
        ErrorKind::Runtime => ExcType::RuntimeError,
    };
    MontyException::new(kind, Some(error.message))
}

/// The last line of Python's error text: `Type: message`.
fn summary(error: &MontyException) -> String {
    error
        .to_string()
        .lines()
        .last()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn classify(error: &MontyException, requests_refused: bool) -> FailureKind {
    if requests_refused {
        return FailureKind::TooManyGameRequests;
    }
    if summary(error).contains("step limit exceeded") {
        return FailureKind::OutOfSteps;
    }
    match error.exc_type() {
        ExcType::SyntaxError => FailureKind::Syntax,
        ExcType::MemoryError => FailureKind::OutOfMemory,
        _ => FailureKind::Raised,
    }
}

/// Runs one job to its end, asking the calling thread for what the script needs from the game.
fn execute(
    job: Job,
    allowances: Allowances,
    events: &Sender<Event>,
    answers: &Receiver<Answer>,
) -> Finished {
    let Job {
        mut repl,
        code,
        settings,
    } = job;
    repl.set_os_policy(pinned_policy(&settings));
    let steps_before = repl.tracker().steps();
    let mut printed = String::new();
    let mut requests: u32 = 0;
    let mut requests_refused = false;

    let mut progress = repl.feed_start(
        &code,
        vec![],
        PrintWriter::CollectString(&mut printed, Some(allowances.printed_bytes)),
    );
    let (repl, result) = loop {
        let current = match progress {
            Ok(current) => current,
            Err(failed) => {
                let kind = classify(&failed.error, requests_refused);
                break (
                    Some(Box::new(failed.repl)),
                    Err(ScriptFailure {
                        kind,
                        message: summary(&failed.error),
                    }),
                );
            }
        };
        let print = PrintWriter::CollectString(&mut printed, Some(allowances.printed_bytes));
        let over_allowance = requests >= allowances.game_requests;
        progress = match current {
            ReplProgress::Complete { repl, value } => {
                let is_none = value.type_name() == "NoneType";
                let repr = value.py_repr();
                let text = value
                    .as_ref()
                    .as_str()
                    .map_or_else(|| repr.clone(), str::to_owned);
                let plain = from_monty(value.as_ref(), 0).ok();
                break (
                    Some(Box::new(repl)),
                    Ok(Returned {
                        repr,
                        text,
                        is_none,
                        value: plain,
                    }),
                );
            }
            ReplProgress::NameLookup(lookup) if over_allowance => {
                requests_refused = true;
                lookup.abort(too_many_requests(allowances), print)
            }
            ReplProgress::FunctionCall(call) if over_allowance => {
                requests_refused = true;
                call.abort(too_many_requests(allowances), print)
            }
            ReplProgress::NameLookup(lookup) => {
                requests += 1;
                let request = match lookup.object_id() {
                    Some(object) => Request::Attribute(id_of(object), lookup.name.clone()),
                    None => Request::Global(lookup.name.clone()),
                };
                let result = match ask(events, answers, request) {
                    Some(Ok(Some(value))) => NameLookupResult::Value(value.to_monty()),
                    Some(Ok(None)) => NameLookupResult::Undefined,
                    Some(Err(error)) => NameLookupResult::Error(exception(error)),
                    None => return abandoned(),
                };
                lookup.resume(result, print)
            }
            ReplProgress::FunctionCall(function_call) => {
                requests += 1;
                let result = match convert_arguments(&function_call) {
                    Err(error) => ExtFunctionResult::Error(exception(error)),
                    Ok((arguments, keywords)) => {
                        let request = Request::Call(ScriptCall {
                            receiver: function_call.object_id.map(id_of),
                            function: function_call.function_name.clone(),
                            arguments,
                            keywords,
                        });
                        match ask(events, answers, request) {
                            Some(Ok(value)) => ExtFunctionResult::Return(
                                value.unwrap_or(ScriptValue::None).to_monty(),
                            ),
                            Some(Err(error)) => ExtFunctionResult::Error(exception(error)),
                            None => return abandoned(),
                        }
                    }
                };
                function_call.resume(result, print)
            }
            ReplProgress::OsCall(call) => call.abort(
                MontyException::new(
                    ExcType::NotImplementedError,
                    Some("a script cannot reach the operating system".to_owned()),
                ),
                print,
            ),
            ReplProgress::ResolveFutures(futures) => futures.abort(
                MontyException::new(
                    ExcType::NotImplementedError,
                    Some("a script cannot wait on futures".to_owned()),
                ),
                print,
            ),
        };
    };
    let steps = repl.as_ref().map_or(0, |repl| {
        repl.tracker().steps().saturating_sub(steps_before)
    });
    Finished {
        repl,
        outcome: RunOutcome {
            printed,
            result,
            steps,
            game_requests: requests,
        },
    }
}

fn too_many_requests(allowances: Allowances) -> MontyException {
    MontyException::new(
        ExcType::RuntimeError,
        Some(format!(
            "this run asked the game more than {} times",
            allowances.game_requests
        )),
    )
}

/// What the loop gives when the calling thread went away mid-run: there is nobody to report to.
fn abandoned() -> Finished {
    Finished {
        repl: None,
        outcome: lost(),
    }
}

fn ask(events: &Sender<Event>, answers: &Receiver<Answer>, request: Request) -> Option<Answer> {
    events.send(Event::Ask(request)).ok()?;
    answers.recv().ok()
}

type Arguments = (Vec<ScriptValue>, Vec<(String, ScriptValue)>);

fn convert_arguments(call: &ReplFunctionCall) -> Result<Arguments, ScriptError> {
    let refuse = |refusal: Refusal| ScriptError::new(ErrorKind::Type, refusal.message());
    let mut arguments = Vec::new();
    for argument in call.args.args() {
        arguments.push(from_monty(argument, 0).map_err(refuse)?);
    }
    let mut keywords = Vec::new();
    for (name, value) in call.args.kwargs() {
        let name = name.as_str().unwrap_or_default().to_owned();
        keywords.push((name, from_monty(value, 0).map_err(refuse)?));
    }
    Ok((arguments, keywords))
}
