//! The interpreter's thread, the sessions it runs, and the loop that answers a script's questions.

mod keeping;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

use monty::{InlineCall, InlineHost, MontyRepl, ReplProgress};
use monty_types::{
    CallArgs, CompileOptions, DateTimeSource, ExcType, ExtFunctionResult, MontyException,
    MontyObject, MontyUuid, NameLookupResult, OsPolicy, PrintWriter, ProcessTime, RandomSeed,
    RandomStart, ResourceLimits, ResourceTracker, SandboxTimeZone, SleepMode,
};

use self::keeping::Surroundings;
use crate::{
    kept::{KeptSession, KeptValue, NotRestored},
    value::{
        Allowance, ObjectId, Refusal, ScriptValue, arguments_room, data_from_monty, from_monty,
        id_of,
    },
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
    /// What a run may copy between the script and the game, in the arguments it gives and the answers it gets, counted
    /// as [`KeptValue::room`](crate::KeptValue::room) counts. The steps do not see this work.
    pub copied_bytes_per_run: usize,
    /// What a session's record may hold of values, and as much again of statements ([`ScriptSession::kept`]). Nought
    /// keeps no record.
    pub kept_bytes: usize,
}

impl Default for ScriptLimits {
    fn default() -> Self {
        Self {
            steps_per_run: 1_000_000,
            memory_bytes: 8 * 1024 * 1024,
            recursion_depth: MAXIMUM_RECURSION_DEPTH,
            game_requests_per_run: 2_000,
            printed_bytes: 16 * 1024,
            copied_bytes_per_run: 4 * 1024 * 1024,
            kept_bytes: 256 * 1024,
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
    /// When the value of a run is not plain data (an instance of a class, a handle, a dictionary), the session is asked
    /// about it, with the run's own `repr` running. With `None` it is asked for `repr(value)`, which a prompt shows. With the
    /// name of a function of the session, the function is called with the value and what it gives is the run's value: a
    /// place that needs a value, such as a hole in a line, says here how the session turns its own objects into one.
    pub value_through: Option<String>,
    /// Values the session is handed by name before the code runs, which then holds them like what a record brings back:
    /// how a function that is run for another is given its arguments.
    pub inputs: Vec<(String, KeptValue)>,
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
    /// The run copied more between itself and the game than its allowance.
    TooMuchCopied,
    /// The interpreter stopped without an answer. The session is empty again.
    InterpreterLost,
}

/// A run that ended with an error: what kind, and the last line Python would print (`ValueError: not a number`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptFailure {
    pub kind: FailureKind,
    pub message: String,
    /// The line of the code that was run where it failed, counted from 1, if the failure came from a line of it. (In a
    /// function that an earlier run defined it is the line that called the function.)
    pub line: Option<u32>,
}

/// What a run gave, as the text a line shows. For a value that is not plain data the texts are the session's own (see
/// [`RunSettings::value_through`]).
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
    /// What of the session's record did not come back, in the run that put the record back.
    pub not_restored: Vec<NotRestored>,
    /// Names that this run made too large for the record.
    pub newly_too_large: Vec<String>,
}

/// One player's (or one block's) interpreter state: its variables and definitions, kept between lines.
#[derive(Debug)]
pub struct ScriptSession {
    limits: ScriptLimits,
    repl: Option<Box<MontyRepl>>,
    /// What every session of this kind starts with.
    prelude: Option<Arc<str>>,
    /// Whether the interpreter has still to run the prelude and be given back the record.
    unprepared: bool,
    /// The prelude's globals the game may answer with.
    offered: Arc<[String]>,
    /// The functions of the game that are given plain data of every kind.
    data_functions: Arc<BTreeSet<String>>,
    /// The functions of the game that may be asked while the prelude runs and a record is put back.
    restoring_functions: Arc<BTreeSet<String>>,
    /// How the record keeps objects of the prelude's, if it keeps any.
    kept_objects: Option<Arc<keeping::KeptObjects>>,
    /// The classes of the game's handles that a record and a function that takes data may hold as references.
    references: Arc<BTreeSet<u128>>,
    /// What the session held after its last run, in the form that lasts.
    kept: Arc<KeptSession>,
    around: Surroundings,
    /// Whether `eval()`, `exec()` and the like work in it.
    compiles_at_runtime: bool,
}

impl ScriptSession {
    pub fn new(limits: ScriptLimits) -> Self {
        let repl = fresh_repl(&limits);
        Self {
            limits,
            repl: Some(Box::new(repl)),
            prelude: None,
            unprepared: false,
            offered: Arc::from([]),
            data_functions: Arc::default(),
            restoring_functions: Arc::default(),
            kept_objects: None,
            references: Arc::default(),
            kept: Arc::default(),
            around: Surroundings::default(),
            compiles_at_runtime: true,
        }
    }

    /// A session in which nothing is turned into code while it runs: `eval()`, `exec()` and annotation strings that are
    /// evaluated raise `RuntimeError`. For code that runs with more power than whoever hands it its arguments has.
    pub fn without_runtime_compilation(mut self) -> Self {
        self.compiles_at_runtime = false;
        self
    }

    /// Lets the record keep, and the functions that take data take, the handles the game makes of these classes (by the
    /// number the game gave the class, [`ScriptClass::id`](crate::ScriptClass)) as references to the things they stand for
    /// ([`crate::KeptValue::Reference`]). What it does not name stays unkept: a handle of three numbers, the server itself.
    pub fn keeping_references_to(mut self, class_ids: &[u128]) -> Self {
        self.references = Arc::new(class_ids.iter().copied().collect());
        self
    }

    /// Lets the game answer with objects the prelude made ([`ScriptValue::Offered`]): each of these globals as the
    /// prelude left it. The prelude has to go on holding them.
    pub fn offering(mut self, globals: &[&str]) -> Self {
        self.offered = globals.iter().map(|name| (*name).to_owned()).collect();
        self
    }

    /// Gives these functions of the game their arguments as plain data of every kind a record keeps, dictionaries and
    /// sets among them ([`ScriptValue::Data`]). Any other function is given only what [`ScriptValue`] otherwise holds.
    pub fn giving_data_to(mut self, functions: &[&str]) -> Self {
        self.data_functions = Arc::new(functions.iter().map(|name| (*name).to_owned()).collect());
        self
    }

    /// Lets these functions of the game be asked while the prelude runs and the record is put back, which asks nothing
    /// else. They must be answered from their arguments alone, with no effect on the world and no time to answer: the
    /// handle of a player from their key is one. What they are asked then does not count in the allowance of the first
    /// line (at most as many are answered as a run may ask).
    pub fn answering_while_restoring(mut self, functions: &[&str]) -> Self {
        self.restoring_functions =
            Arc::new(functions.iter().map(|name| (*name).to_owned()).collect());
        self
    }

    /// A session that first runs `prelude`: the definitions the game wants every script to have (classes and functions).
    /// It runs before the session's first line, with a step budget of its own, may not ask anything of the game, and counts
    /// in the session's memory. If the interpreter is lost, the fresh session runs it again.
    pub fn with_prelude(limits: ScriptLimits, prelude: Arc<str>) -> Self {
        let mut session = Self::new(limits);
        session.prelude = Some(prelude);
        session.unprepared = true;
        session
    }

    /// Keeps objects of the prelude's in the record: for a global holding an object of one of the `kinds` (by the name
    /// of its type), the prelude's function `written_by` is called with the object and the global's name, and gives the
    /// statement that makes it again, or `None`. The function may ask nothing of the game, and all such calls after a
    /// run share the steps of one run.
    pub fn keeping_objects(mut self, kinds: &[&str], written_by: &str) -> Self {
        self.kept_objects = Some(Arc::new(keeping::KeptObjects {
            kinds: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
            written_by: written_by.to_owned(),
        }));
        self
    }

    /// A session that begins with what a record holds: before its first line, after the prelude, the values are handed
    /// in and the statements run, asking nothing of the game. The run says what did not come back.
    pub fn with_kept(mut self, record: KeptSession) -> Self {
        self.unprepared = self.unprepared || !record.is_empty();
        self.kept = Arc::new(record);
        self
    }

    /// What the session holds, in the form that lasts, as its last run left it (or as it was given, before the first).
    /// What the prelude and the game bound is no part of it.
    pub fn kept(&self) -> &KeptSession {
        &self.kept
    }

    /// The same, to keep what a later run may look at while this session is lent out.
    pub fn kept_shared(&self) -> Arc<KeptSession> {
        Arc::clone(&self.kept)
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
    .with_last_value_binding()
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
    Printed(String),
    Ask(Request),
    Finished(Box<Finished>),
}

struct Finished {
    repl: Option<Box<MontyRepl>>,
    /// Whether the session still has its prelude to run.
    unprepared: bool,
    /// What the run learnt of the session, when it got that far.
    learnt: Option<(Arc<KeptSession>, Surroundings)>,
    outcome: RunOutcome,
}

struct Job {
    repl: Box<MontyRepl>,
    limits: ScriptLimits,
    /// Whether the prelude and the record are still to go into the interpreter.
    unprepared: bool,
    prelude: Option<Arc<str>>,
    offered: Arc<[String]>,
    data_functions: Arc<BTreeSet<String>>,
    restoring_functions: Arc<BTreeSet<String>>,
    kept_objects: Option<Arc<keeping::KeptObjects>>,
    references: Arc<BTreeSet<u128>>,
    kept: Arc<KeptSession>,
    around: Surroundings,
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
        // (a session whose interpreter was lost starts again from its record)
        let mut repl = session.repl.take().unwrap_or_else(|| {
            session.unprepared = session.prelude.is_some() || !session.kept.is_empty();
            session.around = Surroundings::default();
            Box::new(fresh_repl(&session.limits))
        });
        repl.set_runtime_compilation(session.compiles_at_runtime);
        let worker = self.worker.get_or_insert_with(spawn_worker);
        let job = Job {
            repl,
            limits: session.limits.clone(),
            unprepared: session.unprepared,
            prelude: session.prelude.clone(),
            offered: Arc::clone(&session.offered),
            data_functions: Arc::clone(&session.data_functions),
            restoring_functions: Arc::clone(&session.restoring_functions),
            kept_objects: session.kept_objects.clone(),
            references: Arc::clone(&session.references),
            kept: Arc::clone(&session.kept),
            around: session.around.clone(),
            code: code.to_owned(),
            settings: settings.clone(),
        };
        if worker.jobs.send(job).is_err() {
            self.worker = None;
            return lost();
        }
        loop {
            match worker.events.recv() {
                Ok(Event::Printed(text)) => world.printed(&text),
                Ok(Event::Ask(request)) => {
                    let reply = answer(world, request);
                    if worker.answers.send(reply).is_err() {
                        self.worker = None;
                        return lost();
                    }
                }
                Ok(Event::Finished(finished)) => {
                    session.repl = finished.repl;
                    session.unprepared = finished.unprepared;
                    if let Some((kept, around)) = finished.learnt {
                        session.kept = kept;
                        session.around = around;
                    }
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
            line: None,
        }),
        steps: 0,
        game_requests: 0,
        not_restored: Vec::new(),
        newly_too_large: Vec::new(),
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
    copied_bytes: usize,
}

fn spawn_worker() -> Worker {
    let (jobs, job_receiver) = mpsc::channel::<Job>();
    let (event_sender, events) = mpsc::channel::<Event>();
    let (answers, answer_receiver) = mpsc::channel::<Answer>();
    let answer_receiver = Arc::new(Mutex::new(answer_receiver));
    let handle = thread::Builder::new()
        .name("script-interpreter".to_owned())
        .stack_size(INTERPRETER_STACK_BYTES)
        .spawn(move || {
            while let Ok(job) = job_receiver.recv() {
                let finished = execute(job, &event_sender, &answer_receiver);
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

/// The line of the snippet that failed. Each snippet fed has a name of its own: the outermost frame is the snippet's,
/// and the innermost frame of that name is the line of it nearest the failure.
fn line_of(error: &MontyException) -> Option<u32> {
    let frames = error.traceback();
    let snippet = &frames.first()?.filename;
    frames
        .iter()
        .rev()
        .find(|frame| frame.filename == *snippet)
        .map(|frame| frame.start.line)
}

/// Whether code stops where more of it must follow: an open bracket or triple-quoted text, a line that opens a block,
/// a decorator. Code that is merely wrong does not, so that running it says what is wrong.
pub fn needs_more_lines(code: &str) -> bool {
    !matches!(
        monty::detect_repl_continuation_mode(code),
        monty::ReplContinuationMode::Complete
    )
}

fn classify(error: &MontyException, stopped_for: Option<FailureKind>) -> FailureKind {
    if let Some(kind) = stopped_for {
        return kind;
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

/// What one job asks of the game and what it may. The loop that feeds the interpreter puts its questions here, and so
/// does the interpreter itself from where it cannot pause (a sort key, a special method of a script's class: the fork's
/// `InlineHost`), so that both are answered, counted and refused alike.
struct Questions {
    allowances: Allowances,
    events: Sender<Event>,
    answers: Arc<Mutex<Receiver<Answer>>>,
    data_functions: Arc<BTreeSet<String>>,
    restoring_functions: Arc<BTreeSet<String>>,
    references: Arc<BTreeSet<u128>>,
    ledger: Mutex<Ledger>,
}

#[derive(Default)]
struct Ledger {
    /// False while the prelude runs and the record is put back, which may ask nothing.
    may_ask: bool,
    /// The globals the game has answered for.
    answered: Vec<String>,
    /// How much of what the job printed the calling thread has been handed.
    told: usize,
    requests: u32,
    /// What the job has copied between the script and the game.
    copied: usize,
    /// Why the host ended the snippet at hand, if it did.
    stopped_for: Option<FailureKind>,
    /// Whether the calling thread went away: there is nobody to answer or to report to.
    abandoned: bool,
    /// What the prelude offers, by name.
    offered: Arc<BTreeMap<String, MontyObject>>,
}

impl Questions {
    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.ledger
            .lock()
            .expect("nothing panics while it holds the ledger")
    }

    /// Counts one more question, or says why the snippet ends here.
    fn count(&self, ledger: &mut Ledger) -> Result<(), MontyException> {
        if ledger.requests >= self.allowances.game_requests {
            ledger.stopped_for = Some(FailureKind::TooManyGameRequests);
            return Err(too_many_requests(self.allowances));
        }
        ledger.requests += 1;
        Ok(())
    }

    /// Counts `room` more as copied between the script and the game, or says why the snippet ends here.
    fn copy(&self, room: usize) -> Result<(), MontyException> {
        let mut ledger = self.ledger();
        ledger.copied = ledger.copied.saturating_add(room);
        if ledger.copied > self.allowances.copied_bytes {
            ledger.stopped_for = Some(FailureKind::TooMuchCopied);
            return Err(too_much_copied(self.allowances));
        }
        Ok(())
    }

    fn put(&self, request: Request) -> Result<Answer, MontyException> {
        let answers = self
            .answers
            .lock()
            .expect("only one question waits at a time");
        ask(&self.events, &answers, request).ok_or_else(|| {
            self.ledger().abandoned = true;
            MontyException::new(
                ExcType::RuntimeError,
                Some("there is nobody left to answer".to_owned()),
            )
        })
    }

    /// Counts an answer of the game's as copied. `None` is nothing to copy, so a call that gives nothing back is
    /// either not made or the run goes on.
    fn copy_answer(&self, answer: &ScriptValue) -> Result<(), MontyException> {
        match answer {
            ScriptValue::None => Ok(()),
            answer => self.copy(answer.room()),
        }
    }

    /// A name the interpreter does not know, or an attribute of a thing of the game. The error ends the snippet.
    fn look_up(
        &self,
        name: &str,
        object: Option<MontyUuid>,
    ) -> Result<NameLookupResult, MontyException> {
        {
            let mut ledger = self.ledger();
            if !ledger.may_ask {
                return Ok(NameLookupResult::Undefined);
            }
            self.count(&mut ledger)?;
        }
        let request = match object {
            Some(object) => Request::Attribute(id_of(object), name.to_owned()),
            None => Request::Global(name.to_owned()),
        };
        Ok(match self.put(request)? {
            Ok(Some(value)) => {
                self.copy_answer(&value)?;
                if object.is_none() {
                    self.ledger().answered.push(name.to_owned());
                }
                match self.for_the_script(&value) {
                    Ok(value) => NameLookupResult::Value(value),
                    Err(error) => NameLookupResult::Error(exception(error)),
                }
            }
            Ok(None) => NameLookupResult::Undefined,
            Err(error) => NameLookupResult::Error(exception(error)),
        })
    }

    /// A call of a function or method of the game, with `printed` all the job has printed. The error ends the snippet.
    fn call(
        &self,
        function: &str,
        arguments: &CallArgs,
        receiver: Option<MontyUuid>,
        printed: &str,
    ) -> Result<ExtFunctionResult, MontyException> {
        {
            let mut ledger = self.ledger();
            if !ledger.may_ask && !self.restoring_functions.contains(function) {
                return Err(not_while_preparing());
            }
            self.count(&mut ledger)?;
        }
        // (the interpreter has written the arguments out already, whatever becomes of them)
        self.copy(arguments_room(arguments))?;
        let as_data = receiver.is_none() && self.data_functions.contains(function);
        let (arguments, keywords) = match convert_arguments(arguments, as_data, &self.references) {
            Ok(converted) => converted,
            Err(error) => return Ok(ExtFunctionResult::Error(exception(error))),
        };
        if !self.tell(printed) {
            self.ledger().abandoned = true;
        }
        let request = Request::Call(ScriptCall {
            receiver: receiver.map(id_of),
            function: function.to_owned(),
            arguments,
            keywords,
        });
        Ok(match self.put(request)? {
            Ok(value) => {
                let value = value.unwrap_or(ScriptValue::None);
                self.copy_answer(&value)?;
                match self.for_the_script(&value) {
                    Ok(value) => ExtFunctionResult::Return(value),
                    Err(error) => ExtFunctionResult::Error(exception(error)),
                }
            }
            Err(error) => ExtFunctionResult::Error(exception(error)),
        })
    }

    /// An answer of the game's as the interpreter takes it.
    fn for_the_script(&self, value: &ScriptValue) -> Result<MontyObject, ScriptError> {
        match value {
            ScriptValue::Offered(name) => {
                self.ledger().offered.get(name).cloned().ok_or_else(|| {
                    ScriptError::new(ErrorKind::Runtime, format!("nothing is offered as {name}"))
                })
            }
            other => Ok(other.to_monty()),
        }
    }

    /// Hands the calling thread what has been printed and not yet handed over. False when it went away.
    fn tell(&self, printed: &str) -> bool {
        let mut ledger = self.ledger();
        if ledger.told >= printed.len() {
            return true;
        }
        let new = printed[ledger.told..].to_owned();
        ledger.told = printed.len();
        self.events.send(Event::Printed(new)).is_ok()
    }
}

impl InlineHost for Questions {
    fn look_up(
        &self,
        name: &str,
        object_id: Option<MontyUuid>,
        _print: &mut PrintWriter<'_>,
    ) -> Result<NameLookupResult, MontyException> {
        Questions::look_up(self, name, object_id)
    }

    fn call(
        &self,
        call: InlineCall,
        print: &mut PrintWriter<'_>,
    ) -> Result<ExtFunctionResult, MontyException> {
        let printed = match print {
            PrintWriter::CollectString(printed, _) => printed.as_str(),
            _ => "",
        };
        Questions::call(
            self,
            &call.function_name,
            &call.args,
            call.object_id,
            printed,
        )
    }
}

/// One job on the interpreter's thread: the line, the prelude before it if the session still needs it, and the question
/// about its value after it, with what they print and ask counted together.
struct Drive {
    questions: Arc<Questions>,
    printed: String,
}

/// How one snippet ended.
enum Fed {
    Value(Box<MontyRepl>, MontyObject),
    Failed(Box<MontyRepl>, ScriptFailure),
    /// The calling thread went away: there is nobody to report to.
    Abandoned,
}

impl Drive {
    /// Feeds one snippet, asking the calling thread for what it needs from the game.
    fn feed(&mut self, repl: Box<MontyRepl>, code: &str) -> Fed {
        self.feed_with(repl, code, Vec::new())
    }

    /// Feeds one snippet with values bound under names before it runs.
    fn feed_with(
        &mut self,
        repl: Box<MontyRepl>,
        code: &str,
        inputs: Vec<(String, MontyObject)>,
    ) -> Fed {
        let questions = Arc::clone(&self.questions);
        let printed_bytes = questions.allowances.printed_bytes;
        questions.ledger().stopped_for = None;
        macro_rules! writer {
            () => {
                PrintWriter::CollectString(&mut self.printed, Some(printed_bytes))
            };
        }
        let mut progress = repl.feed_start(code, inputs, writer!());
        loop {
            if questions.ledger().abandoned {
                return Fed::Abandoned;
            }
            let current = match progress {
                Ok(current) => current,
                Err(failed) => {
                    let kind = classify(&failed.error, questions.ledger().stopped_for);
                    let failure = ScriptFailure {
                        kind,
                        message: summary(&failed.error),
                        line: line_of(&failed.error),
                    };
                    return Fed::Failed(Box::new(failed.repl), failure);
                }
            };
            progress = match current {
                ReplProgress::Complete { repl, value } => return Fed::Value(Box::new(repl), value),
                ReplProgress::NameLookup(lookup) => {
                    match questions.look_up(&lookup.name, lookup.object_id()) {
                        Ok(result) => lookup.resume(result, writer!()),
                        Err(stop) => lookup.abort(stop, writer!()),
                    }
                }
                ReplProgress::FunctionCall(call) => {
                    let answer = questions.call(
                        &call.function_name,
                        &call.args,
                        call.object_id,
                        &self.printed,
                    );
                    match answer {
                        Ok(result) => call.resume(result, writer!()),
                        Err(stop) => call.abort(stop, writer!()),
                    }
                }
                ReplProgress::OsCall(call) => call.abort(
                    MontyException::new(
                        ExcType::NotImplementedError,
                        Some("a script cannot reach the operating system".to_owned()),
                    ),
                    writer!(),
                ),
                ReplProgress::ResolveFutures(futures) => futures.abort(
                    MontyException::new(
                        ExcType::NotImplementedError,
                        Some("a script cannot wait on futures".to_owned()),
                    ),
                    writer!(),
                ),
            };
        }
    }

    /// What a value that came of a line shows. Plain data shows as it is; for anything else, and for data too large to
    /// copy out, the session is asked, with `_` still naming the value.
    fn returned(
        &mut self,
        mut repl: Box<MontyRepl>,
        value: &MontyObject,
        value_through: Option<&str>,
    ) -> Looked {
        if let Some(returned) = taken(value) {
            return Looked::Returned(repl, returned);
        }
        repl.set_last_value_binding(false);
        let looked = self.asked_about(repl, value_through);
        match looked {
            Looked::Returned(mut repl, returned) => {
                repl.set_last_value_binding(true);
                Looked::Returned(repl, returned)
            }
            Looked::Failed(mut repl, failure) => {
                repl.set_last_value_binding(true);
                Looked::Failed(repl, failure)
            }
            Looked::Abandoned => Looked::Abandoned,
        }
    }

    /// Asks the session about the value `_`: through the function named, whose answer is then the value, or else for the
    /// text a prompt shows, which the interpreter makes under the run's own budget.
    fn asked_about(&mut self, repl: Box<MontyRepl>, value_through: Option<&str>) -> Looked {
        let value_of_it = match value_through {
            Some(function) => format!("{function}(_)"),
            None => "_".to_owned(),
        };
        let repl = match value_through {
            Some(_) => match self.feed(repl, &value_of_it) {
                Fed::Value(repl, answer) => match taken(&answer) {
                    Some(returned) => return Looked::Returned(repl, returned),
                    None => repl,
                },
                Fed::Failed(repl, failure) => return Looked::Failed(repl, failure),
                Fed::Abandoned => return Looked::Abandoned,
            },
            None => repl,
        };
        match self.feed(repl, &format!("repr({value_of_it})")) {
            Fed::Value(repl, answer) => {
                let repr = answer.as_ref().as_str().unwrap_or_default().to_owned();
                let returned = Returned {
                    text: repr.clone(),
                    repr,
                    is_none: false,
                    value: None,
                };
                Looked::Returned(repl, returned)
            }
            Fed::Failed(repl, failure) => Looked::Failed(repl, failure),
            Fed::Abandoned => Looked::Abandoned,
        }
    }
}

/// How a line ended, its value looked at.
enum Looked {
    Returned(Box<MontyRepl>, Returned),
    Failed(Box<MontyRepl>, ScriptFailure),
    Abandoned,
}

/// A value that is `None` or plain data small enough to copy out, as the interpreter writes it for the host; `None` for
/// anything else, of which nothing may be written here: writing a value that repeats itself builds every repetition.
fn taken(value: &MontyObject) -> Option<Returned> {
    let is_none = value.type_name() == "NoneType";
    let plain = from_monty(value.as_ref(), 0, &mut Allowance::default()).ok();
    if !is_none && plain.is_none() {
        return None;
    }
    let repr = value.py_repr();
    let text = value
        .as_ref()
        .as_str()
        .map_or_else(|| repr.clone(), str::to_owned);
    Some(Returned {
        repr,
        text,
        is_none,
        value: plain,
    })
}

fn not_while_preparing() -> MontyException {
    MontyException::new(
        ExcType::RuntimeError,
        Some("a prelude cannot ask anything of the game".to_owned()),
    )
}

/// Runs one job to its end.
fn execute(job: Job, events: &Sender<Event>, answers: &Arc<Mutex<Receiver<Answer>>>) -> Finished {
    let Job {
        mut repl,
        limits,
        unprepared,
        prelude,
        offered,
        data_functions,
        restoring_functions,
        kept_objects,
        references,
        kept,
        mut around,
        code,
        settings,
    } = job;
    repl.set_os_policy(pinned_policy(&settings));
    let questions = Arc::new(Questions {
        allowances: Allowances {
            printed_bytes: limits.printed_bytes,
            game_requests: limits.game_requests_per_run,
            copied_bytes: limits.copied_bytes_per_run,
        },
        events: events.clone(),
        answers: Arc::clone(answers),
        data_functions,
        restoring_functions,
        references: Arc::clone(&references),
        ledger: Mutex::default(),
    });
    questions.ledger().offered = Arc::clone(&around.offered);
    repl.set_inline_host(Some(Arc::clone(&questions) as Arc<dyn InlineHost>));
    let mut drive = Drive {
        questions,
        printed: String::new(),
    };
    let mut not_restored = Vec::new();
    if unprepared {
        if let Some(prelude) = prelude {
            repl = match drive.feed(repl, &prelude) {
                Fed::Value(repl, _) => repl,
                Fed::Failed(repl, failure) => {
                    let failure = ScriptFailure {
                        kind: failure.kind,
                        message: format!("the session could not be prepared: {}", failure.message),
                        line: None,
                    };
                    return finish(drive, Some(repl), true, Err(failure), 0);
                }
                Fed::Abandoned => return abandoned(),
            };
            around.prelude = Arc::new(keeping::as_the_prelude_left_it(&repl, limits.kept_bytes));
            let mut made = BTreeMap::new();
            for name in offered.iter() {
                repl = match drive.feed(repl, name) {
                    Fed::Value(repl, value) => {
                        made.insert(name.clone(), value);
                        repl
                    }
                    Fed::Failed(repl, failure) => {
                        let failure = ScriptFailure {
                            kind: failure.kind,
                            message: format!(
                                "the session could not be prepared: {}",
                                failure.message
                            ),
                            line: None,
                        };
                        return finish(drive, Some(repl), true, Err(failure), 0);
                    }
                    Fed::Abandoned => return abandoned(),
                };
            }
            around.offered = Arc::new(made);
            drive.questions.ledger().offered = Arc::clone(&around.offered);
        }
        let Some(restored) = drive.restore(repl, &kept, limits.steps_per_run) else {
            return abandoned();
        };
        repl = restored.repl;
        not_restored = restored.not_restored;
        around.waiting = restored.waiting;
        drive.printed.clear();
        {
            let mut ledger = drive.questions.ledger();
            ledger.told = 0;
            // (what the record asked as it came back is the server's, not the line's)
            ledger.requests = 0;
        }
    }
    if !settings.inputs.is_empty() {
        let values: Vec<(&str, &KeptValue)> = settings
            .inputs
            .iter()
            .map(|(name, value)| (name.as_str(), value))
            .collect();
        let mut failures = BTreeMap::new();
        let Some(handed) = drive.hand_in(repl, &values, &mut failures) else {
            return abandoned();
        };
        repl = handed;
        if let Some((name, message)) = failures.into_iter().next() {
            let failure = ScriptFailure {
                kind: FailureKind::Raised,
                message: format!(
                    "what the run was given could not be handed in ({name}): {message}"
                ),
                line: None,
            };
            return finish(drive, Some(repl), true, Err(failure), 0);
        }
    }
    drive.questions.ledger().may_ask = true;
    let steps_before = repl.tracker().steps();
    let (repl, result) = match drive.feed(repl, &code) {
        Fed::Value(repl, value) => {
            match drive.returned(repl, &value, settings.value_through.as_deref()) {
                Looked::Returned(repl, returned) => (repl, Ok(returned)),
                // (it failed in the asking about the value: that is no line of the code)
                Looked::Failed(repl, failure) => (
                    repl,
                    Err(ScriptFailure {
                        line: None,
                        ..failure
                    }),
                ),
                Looked::Abandoned => return abandoned(),
            }
        }
        Fed::Failed(repl, failure) => (repl, Err(failure)),
        Fed::Abandoned => return abandoned(),
    };
    let steps = repl.tracker().steps().saturating_sub(steps_before);
    around
        .answered
        .extend(std::mem::take(&mut drive.questions.ledger().answered));
    let (repl, now, newly_too_large) = if limits.kept_bytes == 0 {
        (repl, Arc::clone(&kept), Vec::new())
    } else {
        let mut globals = repl.global_contents(limits.kept_bytes);
        let repl = match &kept_objects {
            Some(objects) => {
                match drive.write_objects(repl, &mut globals, objects, limits.steps_per_run) {
                    Some(repl) => repl,
                    None => return abandoned(),
                }
            }
            None => repl,
        };
        let now = keeping::keep(globals, &mut around, limits.kept_bytes, &references);
        let newly = keeping::newly_too_large(&kept, &now);
        (repl, Arc::new(now), newly)
    };
    let mut finished = finish(drive, Some(repl), false, result, steps);
    finished.outcome.not_restored = not_restored;
    finished.outcome.newly_too_large = newly_too_large;
    finished.learnt = Some((now, around));
    finished
}

fn finish(
    drive: Drive,
    repl: Option<Box<MontyRepl>>,
    unprepared: bool,
    result: Result<Returned, ScriptFailure>,
    steps: u64,
) -> Finished {
    // (a calling thread that went away hears nothing of this either way)
    drive.questions.tell(&drive.printed);
    // (a session that is not running holds no way to the game)
    let repl = repl.map(|mut repl| {
        repl.set_inline_host(None);
        repl
    });
    let game_requests = drive.questions.ledger().requests;
    Finished {
        repl,
        unprepared,
        learnt: None,
        outcome: RunOutcome {
            printed: drive.printed,
            result,
            steps,
            game_requests,
            not_restored: Vec::new(),
            newly_too_large: Vec::new(),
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

fn too_much_copied(allowances: Allowances) -> MontyException {
    MontyException::new(
        ExcType::RuntimeError,
        Some(format!(
            "this run copied more than {} bytes between the script and the game",
            allowances.copied_bytes
        )),
    )
}

/// What the loop gives when the calling thread went away mid-run: there is nobody to report to.
fn abandoned() -> Finished {
    Finished {
        repl: None,
        unprepared: false,
        learnt: None,
        outcome: lost(),
    }
}

fn ask(events: &Sender<Event>, answers: &Receiver<Answer>, request: Request) -> Option<Answer> {
    events.send(Event::Ask(request)).ok()?;
    answers.recv().ok()
}

type Arguments = (Vec<ScriptValue>, Vec<(String, ScriptValue)>);

fn convert_arguments(
    call: &CallArgs,
    as_data: bool,
    references: &BTreeSet<u128>,
) -> Result<Arguments, ScriptError> {
    let refuse = |refusal: Refusal| ScriptError::new(ErrorKind::Type, refusal.message());
    // (one allowance for all of them: each may be within bounds and all of them together not)
    let mut allowance = Allowance::default();
    let mut taken = |value| {
        if as_data {
            data_from_monty(value, 0, &mut allowance, references).map(ScriptValue::Data)
        } else {
            from_monty(value, 0, &mut allowance)
        }
    };
    let mut arguments = Vec::new();
    for argument in call.args() {
        arguments.push(taken(argument).map_err(refuse)?);
    }
    let mut keywords = Vec::new();
    for (name, value) in call.kwargs() {
        let name = name.as_str().unwrap_or_default().to_owned();
        keywords.push((name, taken(value).map_err(refuse)?));
    }
    Ok((arguments, keywords))
}
