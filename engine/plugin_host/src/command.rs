//! Commands a player types: what each is called, what arguments it takes, and the parsing of a typed line
//! into those arguments, so that a handler never parses text and every command answers a malformed
//! call the same way.

use std::borrow::Cow;

use line_language::{CommandValue, Item};
use namespaced_id::NamespacedId;

/// What an argument is written as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentKind {
    /// Any one word.
    Word,
    /// A finite decimal number, such as `16.5` or `-3`.
    Number,
    /// A whole number, such as `-3`.
    Integer,
    /// A namespaced identifier, such as `base_blocks:lamp`.
    Identifier,
    /// One of a few words, such as `on` or `off`.
    Choice(&'static [&'static str]),
    /// All the words that remain, kept as they were typed. Last in a command.
    Rest,
    /// One word that may also be a number: what a hole or code gives as a number is taken as its text.
    WordOrNumber,
}

impl ArgumentKind {
    /// What a word of this kind is, for the words `must be`.
    fn description(self) -> String {
        match self {
            Self::Word | Self::Rest => "a word".to_owned(),
            Self::WordOrNumber => "a word or a number".to_owned(),
            Self::Number => "a number".to_owned(),
            Self::Integer => "a whole number".to_owned(),
            Self::Identifier => "an identifier like namespace:name".to_owned(),
            Self::Choice([only]) => (*only).to_owned(),
            Self::Choice(choices) => {
                let (last, others) = choices
                    .split_last()
                    .expect("a choice has words to choose from");
                format!("{} or {last}", others.join(", "))
            }
        }
    }
}

/// One argument of a command: a name (shown in capitals in the usage), what it is written as, and
/// whether it may be left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argument {
    name: &'static str,
    kind: ArgumentKind,
    optional: bool,
}

impl Argument {
    const fn new(name: &'static str, kind: ArgumentKind) -> Self {
        Self {
            name,
            kind,
            optional: false,
        }
    }

    pub const fn word(name: &'static str) -> Self {
        Self::new(name, ArgumentKind::Word)
    }

    /// A word that may also be a number, for a command that tells which it was given by looking (`/tp` takes a place or a
    /// coordinate first). The handler reads it with [`Arguments::word`].
    pub const fn word_or_number(name: &'static str) -> Self {
        Self::new(name, ArgumentKind::WordOrNumber)
    }

    pub const fn number(name: &'static str) -> Self {
        Self::new(name, ArgumentKind::Number)
    }

    pub const fn integer(name: &'static str) -> Self {
        Self::new(name, ArgumentKind::Integer)
    }

    pub const fn identifier(name: &'static str) -> Self {
        Self::new(name, ArgumentKind::Identifier)
    }

    /// One of these words. It is shown as the words themselves (`on|off`, or `[all]` when it may be left out), and the handler
    /// reads it with [`Arguments::word`].
    pub const fn choice(name: &'static str, choices: &'static [&'static str]) -> Self {
        assert!(!choices.is_empty(), "a choice has words to choose from");
        Self::new(name, ArgumentKind::Choice(choices))
    }

    /// The words that remain; the handler splits them further itself.
    pub const fn rest(name: &'static str) -> Self {
        Self::new(name, ArgumentKind::Rest)
    }

    /// The argument may be left out (and so may every one after it).
    pub const fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    fn shown(&self) -> String {
        let name = match self.kind {
            ArgumentKind::Choice(choices) => choices.join("|"),
            ArgumentKind::Rest => format!("{}...", self.name.to_uppercase()),
            _ => self.name.to_uppercase(),
        };
        if self.optional {
            format!("[{name}]")
        } else {
            name
        }
    }
}

/// What a command does to the world, from a short fixed list. Permissions are granted by class as well as by name, so every
/// command a player can run on the server says which it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommandClass {
    /// Only tells the player something.
    Read,
    /// Changes the world, the player or the game's rules.
    Change,
    /// Changes who may do what.
    Permission,
    /// Makes something that acts later or by itself (code, a command block).
    Automation,
}

impl CommandClass {
    pub(crate) const ALL: [Self; 4] =
        [Self::Read, Self::Change, Self::Permission, Self::Automation];

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|class| class.name() == name)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Change => "change",
            Self::Permission => "permission",
            Self::Automation => "automation",
        }
    }
}

/// Whom a command is for until an administrator says otherwise: what the pack that has it proposes. Root and the console may
/// use everything (see [`crate::Roots`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DefaultAccess {
    #[default]
    Everyone,
    /// The ops, and root.
    Ops,
    /// Nobody but root.
    Nobody,
}

/// The id of a command or one of its subcommands, as a permission names it: `pack:command.subcommand`. The pack is the part
/// before the colon of the id of the plugin that registered the command. (The parts are not [`NamespacedId`]s: a dot divides them.)
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandId {
    pack: String,
    path: Vec<String>,
}

impl CommandId {
    pub fn new(pack: &str, path: &[&str]) -> Self {
        Self {
            pack: pack.to_owned(),
            path: path.iter().map(|part| (*part).to_owned()).collect(),
        }
    }

    pub fn pack(&self) -> &str {
        &self.pack
    }

    /// The command's name, then the names of the subcommands down to this one.
    pub fn path(&self) -> &[String] {
        &self.path
    }
}

impl std::fmt::Display for CommandId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.pack, self.path.join("."))
    }
}

/// One node of a command's tree: the command itself or a subcommand, with the class it has (its own, or the one it takes from
/// above) and whether typing it runs something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandNode {
    pub id: CommandId,
    pub class: Option<CommandClass>,
    /// A node that has subcommands runs only when it was declared with [`CommandSpec::runs_alone`].
    pub runs: bool,
    /// Whom it is for until an administrator says otherwise.
    pub access: DefaultAccess,
    /// How it is typed when that is not `/` and its name: code is run by `>`, and its permission is shown as `code`.
    pub typed_as: Option<Cow<'static, str>>,
}

/// What a check of permissions is asked about: one command or subcommand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub id: CommandId,
    pub class: CommandClass,
    pub access: DefaultAccess,
}

impl CommandNode {
    /// The node as a check asks about it. (Every command the server runs has a class; the host does not start without.)
    pub(crate) fn asked(&self) -> Asked {
        Asked {
            id: self.id.clone(),
            class: self.class.unwrap_or(CommandClass::Read),
            access: self.access,
        }
    }

    /// The node as a player types it: `/ship push`.
    pub(crate) fn typed(&self) -> String {
        if let Some(typed_as) = &self.typed_as {
            return typed_as.clone().into_owned();
        }
        format!("/{}", self.id.path().join(" "))
    }
}

/// A command whose name is made of letters, digits and `_`, starting with a letter, so that it can be named in code.
fn is_clean_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// The word, in permissions, for doing a command to another player than oneself: `voxunami_cave:tp.others`.
pub(crate) const OTHERS: &str = "others";

/// What a word that names the player a command is about begins with: `player=Alex`.
const PLAYER_PREFIX: &str = "player=";

/// The words of a line without those that name a player, and who they name. Only a word that was typed to begin so names
/// anyone: what a hole gives is never taken for it.
pub(crate) fn split_the_player(items: &[Item]) -> (Vec<Item>, Vec<String>) {
    let mut words = Vec::new();
    let mut named = Vec::new();
    for item in items {
        match item.text.strip_prefix(PLAYER_PREFIX) {
            Some(name) if item.typed_start >= PLAYER_PREFIX.len() => named.push(name.to_owned()),
            _ => words.push(item.clone()),
        }
    }
    (words, named)
}

/// A command: its name, what it does, and either the arguments it takes or the subcommands it has. The usage line, `/help`
/// and the permission ids are made from this tree, so they cannot disagree with what the command accepts.
#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub(crate) name: &'static str,
    pub(crate) summary: &'static str,
    pub(crate) arguments: Vec<Argument>,
    subcommands: Vec<CommandSpec>,
    runs_alone: bool,
    shown_as: &'static [&'static str],
    class: Option<CommandClass>,
    default_access: Option<DefaultAccess>,
    prefix: char,
    names_a_player: bool,
}

impl CommandSpec {
    pub fn new(name: &'static str, summary: &'static str) -> Self {
        Self {
            name,
            summary,
            arguments: Vec::new(),
            subcommands: Vec::new(),
            runs_alone: false,
            shown_as: &[],
            class: None,
            default_access: None,
            prefix: '/',
            names_a_player: false,
        }
    }

    /// What the command does. A subcommand without a class takes its parent's, so one class can be said once for a tree. A
    /// command that a player can run on the server must end up with one: the host refuses to start without.
    pub fn class(mut self, class: CommandClass) -> Self {
        self.class = Some(class);
        self
    }

    /// Whom the command is for until an administrator says otherwise: everyone, if nothing is said. A subcommand that says
    /// nothing takes its parent's.
    pub fn default_access(mut self, access: DefaultAccess) -> Self {
        self.default_access = Some(access);
        self
    }

    /// The command may be told which player it is about (`/tp 0 64 0 player=Alex`, `commands.tp(0, 64, 0, player=them)`):
    /// its handler is then handed that player in place of the one who typed it, and needs no code of its own for it. Doing it
    /// to another is a permission of its own, `command.others`, for ops until an administrator says otherwise, which neither
    /// a grant of the command nor a mark of it gives. For a command, or a subcommand, with no subcommands.
    pub fn can_name_a_player(mut self) -> Self {
        assert!(
            self.subcommands.is_empty(),
            "{}{}: only a command without subcommands can name a player",
            self.prefix,
            self.name
        );
        assert!(
            self.arguments
                .iter()
                .all(|argument| argument.name != "player"),
            "{}{}: an argument is called player already",
            self.prefix,
            self.name
        );
        self.names_a_player = true;
        self
    }

    /// The node the words name: as far down as they name subcommands.
    fn node_at(&self, words: &[&str]) -> &CommandSpec {
        words.iter().fold(self, |node, word| {
            node.subcommands
                .iter()
                .find(|child| child.name == *word)
                .unwrap_or(node)
        })
    }

    /// Whether the command or subcommand the words name can name a player.
    pub(crate) fn names_a_player_at(&self, words: &[&str]) -> bool {
        self.node_at(words).names_a_player
    }

    /// Whether anything of the command can, so that a word that begins `player=` is looked at.
    pub(crate) fn names_a_player_anywhere(&self) -> bool {
        self.names_a_player
            || self
                .subcommands
                .iter()
                .any(CommandSpec::names_a_player_anywhere)
    }

    /// The commands and subcommands, at the words or below them, that can name a player: the path of each from the command.
    pub(crate) fn paths_that_name_a_player(&self, words: &[&str]) -> Vec<Vec<&'static str>> {
        fn walk(
            node: &CommandSpec,
            path: &mut Vec<&'static str>,
            found: &mut Vec<Vec<&'static str>>,
        ) {
            if node.names_a_player {
                found.push(path.clone());
            }
            for child in &node.subcommands {
                path.push(child.name);
                walk(child, path, found);
                path.pop();
            }
        }
        let mut path = vec![self.name];
        let mut node = self;
        for word in words {
            let Some(child) = node.subcommands.iter().find(|child| child.name == *word) else {
                return Vec::new();
            };
            path.push(child.name);
            node = child;
        }
        let mut found = Vec::new();
        walk(node, &mut path, &mut found);
        found
    }

    /// What a check is asked about for doing the command or subcommand the words name to another player.
    pub(crate) fn asked_of_another(&self, pack: &str, words: &[&str]) -> Asked {
        let own = self.asked(pack, words);
        let mut path: Vec<&str> = own.id.path().iter().map(String::as_str).collect();
        path.push(OTHERS);
        Asked {
            id: CommandId::new(pack, &path),
            class: own.class,
            access: DefaultAccess::Ops,
        }
    }

    /// The node the words name, as a check asks about it: this command if there are none (the words are those of
    /// [`Arguments::subcommand`]). `pack` is that of the plugin that has the command.
    pub(crate) fn asked(&self, pack: &str, words: &[&str]) -> Asked {
        let mut node = self;
        let mut path = vec![self.name];
        let mut class = self.class;
        let mut access = self.default_access.unwrap_or_default();
        for word in words {
            let Some(child) = node.subcommands.iter().find(|child| child.name == *word) else {
                break;
            };
            node = child;
            path.push(child.name);
            class = child.class.or(class);
            access = child.default_access.unwrap_or(access);
        }
        Asked {
            id: CommandId::new(pack, &path),
            class: class.unwrap_or(CommandClass::Read),
            access,
        }
    }

    /// The command as someone who may use only what `allowed` says sees it: without the subcommands that are not for them,
    /// and without being typed alone if that is not. `None` if nothing of it is left.
    pub(crate) fn seen_by(
        &self,
        pack: &str,
        allowed: &dyn Fn(&Asked) -> bool,
    ) -> Option<CommandSpec> {
        self.seen_under(
            pack,
            &mut Vec::new(),
            None,
            DefaultAccess::Everyone,
            allowed,
        )
    }

    fn seen_under(
        &self,
        pack: &str,
        path: &mut Vec<&'static str>,
        inherited_class: Option<CommandClass>,
        inherited_access: DefaultAccess,
        allowed: &dyn Fn(&Asked) -> bool,
    ) -> Option<CommandSpec> {
        path.push(self.name);
        let class = self.class.or(inherited_class);
        let access = self.default_access.unwrap_or(inherited_access);
        let asked = Asked {
            id: CommandId::new(pack, path),
            class: class.unwrap_or(CommandClass::Read),
            access,
        };
        let seen = if self.subcommands.is_empty() {
            allowed(&asked).then(|| self.clone())
        } else {
            let subcommands: Vec<CommandSpec> = self
                .subcommands
                .iter()
                .filter_map(|child| child.seen_under(pack, path, class, access, allowed))
                .collect();
            let runs_alone = self.runs_alone && allowed(&asked);
            (runs_alone || !subcommands.is_empty()).then(|| CommandSpec {
                subcommands,
                runs_alone,
                ..self.clone()
            })
        };
        path.pop();
        seen
    }

    /// Whether the command has a subcommand of that name.
    pub(crate) fn has_subcommand(&self, name: &str) -> bool {
        self.subcommands.iter().any(|child| child.name == name)
    }

    /// Whether the command has any subcommand.
    pub(crate) fn has_subcommands(&self) -> bool {
        !self.subcommands.is_empty()
    }

    /// Adds a subcommand: a word typed after this command's name, with its own summary, arguments or subcommands. A command has
    /// arguments or subcommands, never both, and a subcommand is named by a clean lowercase identifier.
    pub fn subcommand(mut self, child: CommandSpec) -> Self {
        assert!(
            self.arguments.is_empty() && self.shown_as.is_empty(),
            "{}{}: a command has arguments or subcommands, not both",
            self.prefix,
            self.name
        );
        assert!(
            !self.names_a_player,
            "{}{}: only a command without subcommands can name a player",
            self.prefix, self.name
        );
        assert!(
            child.name != OTHERS,
            "{}{}: no subcommand is called {OTHERS}, which permissions use for doing a command to another player",
            self.prefix,
            self.name
        );
        assert!(
            is_clean_name(child.name),
            "{}{}: the subcommand {:?} is not a lowercase identifier",
            self.prefix,
            self.name,
            child.name
        );
        assert!(
            !self
                .subcommands
                .iter()
                .any(|existing| existing.name == child.name),
            "{}{}: two subcommands are called {}",
            self.prefix,
            self.name,
            child.name
        );
        self.subcommands.push(child);
        self
    }

    /// A command with subcommands may also be typed with none (`/level` says which level you are in). Without this, a bare
    /// command that has subcommands is answered with its usage.
    pub fn runs_alone(mut self) -> Self {
        self.runs_alone = true;
        self
    }

    /// For a command that tells what it was given apart by looking at it (`/tp` takes a place or three numbers): the ways to
    /// type it, each the words after the name (`""` for none). The usage and `/help` say these; the arguments still say what is
    /// accepted, and a list of commands shows those.
    pub fn shown_as(mut self, forms: &'static [&'static str]) -> Self {
        assert!(
            self.subcommands.is_empty(),
            "{}{}: only a command without subcommands says its forms by hand",
            self.prefix,
            self.name
        );
        self.shown_as = forms;
        self
    }

    pub fn prefix(&self) -> char {
        self.prefix
    }

    /// Every node of the tree, the command first, then each subcommand below it in the order they were added; with the id each
    /// has in permissions.
    pub fn nodes(&self, pack: &str) -> Vec<CommandNode> {
        let mut nodes = Vec::new();
        let access = DefaultAccess::Everyone;
        self.collect_nodes(pack, &mut vec![self.name], None, access, &mut nodes);
        nodes
    }

    fn collect_nodes(
        &self,
        pack: &str,
        path: &mut Vec<&'static str>,
        inherited: Option<CommandClass>,
        inherited_access: DefaultAccess,
        nodes: &mut Vec<CommandNode>,
    ) {
        let class = self.class.or(inherited);
        let access = self.default_access.unwrap_or(inherited_access);
        nodes.push(CommandNode {
            id: CommandId::new(pack, path),
            class,
            runs: self.subcommands.is_empty() || self.runs_alone,
            access,
            typed_as: None,
        });
        if self.names_a_player {
            let typed = format!("/{} on another player", path.join(" "));
            path.push(OTHERS);
            nodes.push(CommandNode {
                id: CommandId::new(pack, path),
                class,
                runs: true,
                access: DefaultAccess::Ops,
                typed_as: Some(typed.into()),
            });
            path.pop();
        }
        for child in &self.subcommands {
            path.push(child.name);
            child.collect_nodes(pack, path, class, access, nodes);
            path.pop();
        }
    }

    /// The ways this node, typed as `shown`, can be typed: `/level, /level list, /level go NAME`.
    fn forms(&self, shown: &str, forms: &mut Vec<String>) {
        if !self.shown_as.is_empty() {
            forms.extend(self.shown_as.iter().map(|words| {
                if words.is_empty() {
                    shown.to_owned()
                } else {
                    format!("{shown} {words}")
                }
            }));
        } else if self.subcommands.is_empty() || self.runs_alone {
            forms.push(self.form_of_arguments(shown));
        }
        for child in &self.subcommands {
            child.forms(&format!("{shown} {}", child.name), forms);
        }
    }

    fn form_of_arguments(&self, shown: &str) -> String {
        let mut form = shown.to_owned();
        for argument in &self.arguments {
            form.push(' ');
            form.push_str(&argument.shown());
        }
        form
    }

    /// Every way to type this node, which is typed as `shown`, divided by commas.
    fn usage_typed_as(&self, shown: &str) -> String {
        let mut forms = Vec::new();
        self.forms(shown, &mut forms);
        forms.join(", ")
    }

    /// The command as it is typed: its prefix and name.
    fn typed_name(&self) -> String {
        format!("{}{}", self.prefix, self.name)
    }

    /// The command in one short piece, for a list of commands: `/level [list|go]` for one with subcommands that also runs
    /// alone, `/pen up|down` for one that does not, and the name and arguments for any other.
    pub fn listing(&self) -> String {
        self.listing_typed_as(&self.typed_name())
    }

    fn listing_typed_as(&self, shown: &str) -> String {
        if self.subcommands.is_empty() {
            return self.form_of_arguments(shown);
        }
        let names: Vec<&str> = self.subcommands.iter().map(|child| child.name).collect();
        let names = names.join("|");
        if self.runs_alone {
            format!("{shown} [{names}]")
        } else {
            format!("{shown} {names}")
        }
    }

    /// What `/help` says of the command, or of the subcommand the words name: a line with how it is typed, a colon and its
    /// summary, and for one with subcommands the lines of each below it after that. None when the words name no subcommand.
    pub fn describe(&self, words: &[&str]) -> Option<Vec<String>> {
        let mut node = self;
        let mut shown = self.typed_name();
        for word in words {
            node = node.subcommands.iter().find(|child| child.name == *word)?;
            shown = format!("{shown} {}", node.name);
        }
        let mut lines = Vec::new();
        node.describe_into(&shown, &mut lines);
        Some(lines)
    }

    fn describe_into(&self, shown: &str, lines: &mut Vec<String>) {
        let typed = if self.subcommands.is_empty() {
            self.usage_typed_as(shown)
        } else {
            self.listing_typed_as(shown)
        };
        lines.push(format!("{typed}: {}", self.summary));
        for child in &self.subcommands {
            child.describe_into(&format!("{shown} {}", child.name), lines);
        }
    }

    /// The character a player types before the name: `/` for the server's commands (the default) and
    /// `.` for the window's.
    pub fn with_prefix(mut self, prefix: char) -> Self {
        self.prefix = prefix;
        self
    }

    /// Adds the next argument. A command is written by its plugin, so a mistake in its shape is a
    /// mistake in the plugin and panics: a `Rest` argument must be last, and once an argument is optional
    /// every later one must be too.
    pub fn argument(mut self, argument: Argument) -> Self {
        assert!(
            self.subcommands.is_empty(),
            "{}{}: a command has arguments or subcommands, not both",
            self.prefix,
            self.name
        );
        if let Some(last) = self.arguments.last() {
            assert!(
                last.kind != ArgumentKind::Rest,
                "/{}: nothing can follow a rest argument",
                self.name
            );
            assert!(
                !last.optional || argument.optional,
                "/{}: a required argument cannot follow an optional one",
                self.name
            );
        }
        self.arguments.push(argument);
        self
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn summary(&self) -> &'static str {
        self.summary
    }

    /// Checks the words typed after the command's name. The error is the reply to give the player: the
    /// usage, and for a word that is not what its argument is, which one.
    pub fn parse<'text>(&self, words: &[&'text str]) -> Result<Arguments<'text>, String> {
        Arguments::parse(self, words)
    }

    /// Checks the words of a line whose holes have been filled in (see [`line_language`]). A word that is a hole and nothing else
    /// fills an argument with the value the hole gave, if it is of the kind the argument is, and is refused if it is not: nothing
    /// is converted by guessing. A word made of text and a hole is text, and only the last argument, the one that takes the rest,
    /// may be made of that. The error is the reply to give the player.
    pub fn parse_items<'text>(&self, items: &'text [Item]) -> Result<Arguments<'text>, String> {
        Arguments::from_items(self, items)
    }

    /// The words of a call from code, `commands.ship.push(1, y=2, z=3)`, as the items [`CommandSpec::parse_items`] reads:
    /// the subcommands of `path`, then a word for each value, each like a hole that is nothing but its value, so that an
    /// argument takes a value of its kind and refuses any other. A keyword goes by the argument's name; what takes the rest
    /// of the words takes a list as its words. The error says how the command is called.
    pub(crate) fn items_of_call(
        &self,
        path: &[&str],
        positional: &[CommandValue],
        keywords: &[(String, CommandValue)],
    ) -> Result<Vec<Item>, String> {
        let mut node = self;
        let mut shown = self.typed_name();
        for word in path {
            node = node
                .subcommands
                .iter()
                .find(|child| child.name == *word)
                .ok_or_else(|| format!("{shown} has no {word}"))?;
            shown = format!("{shown} {}", node.name);
        }
        let usage = node.usage_typed_as(&shown);
        let mut items: Vec<Item> = path
            .iter()
            .map(|word| Item {
                text: (*word).to_owned(),
                has_hole: false,
                whole: None,
                first_hole: None,
                typed_start: word.len(),
            })
            .collect();
        let given = |value: &CommandValue| Item {
            text: value.to_text(),
            has_hole: true,
            whole: Some(value.clone()),
            first_hole: None,
            typed_start: 0,
        };
        // the player the call names is not one of the arguments: it goes with the words as `player=` typed would
        let mut player = None;
        // each keyword's argument, which no positional value has filled
        let mut named: Vec<Option<&CommandValue>> = vec![None; node.arguments.len()];
        for (name, value) in keywords {
            if name == "player" && node.names_a_player {
                let text = format!("{PLAYER_PREFIX}{}", value.to_text());
                player = Some(Item {
                    typed_start: text.len(),
                    text,
                    has_hole: false,
                    whole: None,
                    first_hole: None,
                });
                continue;
            }
            let upper = name.to_uppercase();
            let Some(position) = node
                .arguments
                .iter()
                .position(|argument| argument.name == name)
            else {
                return Err(format!("usage: {usage}; there is no argument {upper}"));
            };
            if position < positional.len() || named[position].replace(value).is_some() {
                return Err(format!("usage: {usage}; {upper} is given twice"));
            }
        }
        items.extend(positional.iter().map(given));
        let mut missing: Option<&Argument> = None;
        for (position, argument) in node.arguments.iter().enumerate().skip(positional.len()) {
            let Some(value) = named[position] else {
                missing.get_or_insert(argument);
                continue;
            };
            if let Some(missing) = missing {
                return Err(format!(
                    "usage: {usage}; {} cannot be given without {}",
                    argument.name.to_uppercase(),
                    missing.name.to_uppercase()
                ));
            }
            match value {
                CommandValue::List(words) if argument.kind == ArgumentKind::Rest => {
                    items.extend(words.iter().map(given));
                }
                value => items.push(given(value)),
            }
        }
        items.extend(player);
        Ok(items)
    }

    /// How the command is typed: `/tp X Y Z`, with optional arguments in brackets; for a command with subcommands every way it can
    /// be typed, divided by commas: `/level, /level list, /level go NAME`.
    pub fn usage(&self) -> String {
        self.usage_typed_as(&self.typed_name())
    }
}

/// A typed word as the argument of that kind, if it is one. (`Rest` is not a kind of one word.)
fn typed_word(kind: ArgumentKind, word: &str) -> Option<Value<'_>> {
    match kind {
        ArgumentKind::Word | ArgumentKind::WordOrNumber => Some(Value::Word(word)),
        ArgumentKind::Number => word
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(Value::Number),
        ArgumentKind::Integer => word.parse::<i64>().ok().map(Value::Integer),
        ArgumentKind::Identifier => word.parse::<NamespacedId>().ok().map(Value::Identifier),
        ArgumentKind::Choice(choices) => choices.contains(&word).then_some(Value::Word(word)),
        ArgumentKind::Rest => None,
    }
}

/// A value that a hole gave, as the argument of that kind, if it is one: a number takes a whole number or a finite one with a
/// fraction (and never a truth value), a whole number only a whole number, a word and an identifier text. `text` is the text of
/// the value, which a word borrows.
fn typed_value<'text>(
    kind: ArgumentKind,
    given: &CommandValue,
    text: &'text str,
) -> Option<Value<'text>> {
    match (kind, given) {
        (ArgumentKind::WordOrNumber, CommandValue::Integer(_)) => Some(Value::Word(text)),
        (ArgumentKind::WordOrNumber, CommandValue::Float(number)) if number.is_finite() => {
            Some(Value::Word(text))
        }
        (ArgumentKind::Word | ArgumentKind::WordOrNumber, CommandValue::Text(word))
            if !word.is_empty()
                && !word
                    .chars()
                    .any(|character| character.is_whitespace() || character.is_control()) =>
        {
            Some(Value::Word(text))
        }
        (ArgumentKind::Number, CommandValue::Integer(number)) => {
            Some(Value::Number(*number as f64))
        }
        (ArgumentKind::Number, CommandValue::Float(number)) if number.is_finite() => {
            Some(Value::Number(*number))
        }
        (ArgumentKind::Integer, CommandValue::Integer(number)) => Some(Value::Integer(*number)),
        (ArgumentKind::Identifier, CommandValue::Text(word)) => {
            word.parse::<NamespacedId>().ok().map(Value::Identifier)
        }
        (ArgumentKind::Choice(choices), CommandValue::Text(word))
            if choices.contains(&word.as_str()) =>
        {
            Some(Value::Word(text))
        }
        _ => None,
    }
}

/// What to say a hole gave, when it was not what the argument takes.
fn what_was_given(kind: ArgumentKind, given: &CommandValue) -> &'static str {
    match (kind, given) {
        (ArgumentKind::Word, CommandValue::Text(_)) => {
            "text that is empty or holds a blank or control character"
        }
        (ArgumentKind::Choice(_), CommandValue::Text(_)) => "another word",
        _ => given.kind_name(),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value<'text> {
    Absent,
    Word(&'text str),
    Number(f64),
    Integer(i64),
    Identifier(NamespacedId),
    Rest(Vec<&'text str>),
}

/// The arguments of a call, checked against the command's spec. The getters take the position of the
/// argument in the spec; asking for one the spec does not have, or as the wrong kind, is a mistake in
/// the handler and panics.
#[derive(Clone, Debug)]
pub struct Arguments<'text> {
    values: Vec<Value<'text>>,
    subcommand: Vec<&'static str>,
    usage: String,
}

/// Where the words of a call lead in the tree of a command.
struct Reached<'spec> {
    node: &'spec CommandSpec,
    /// The names of the subcommands passed.
    path: Vec<&'static str>,
    /// How many words those were.
    used: usize,
    /// Every way to type the node reached.
    usage: String,
}

/// Walks down the tree of a command by the words that name subcommands. The error, for a word that is no subcommand of the node
/// it follows and for a node that has subcommands, does not run alone and was given none, is the usage of the node got to.
fn descend<'spec, 'word>(
    root: &'spec CommandSpec,
    count: usize,
    word_at: impl Fn(usize) -> &'word str,
) -> Result<Reached<'spec>, String> {
    let mut node = root;
    let mut shown = root.typed_name();
    let mut path = Vec::new();
    let mut used = 0;
    while !node.subcommands.is_empty() {
        if used == count && node.runs_alone {
            break;
        }
        let child = (used < count)
            .then(|| word_at(used))
            .and_then(|word| node.subcommands.iter().find(|child| child.name == word));
        let Some(child) = child else {
            return Err(format!("usage: {}", node.usage_typed_as(&shown)));
        };
        shown = format!("{shown} {}", child.name);
        path.push(child.name);
        node = child;
        used += 1;
    }
    let usage = node.usage_typed_as(&shown);
    Ok(Reached {
        node,
        path,
        used,
        usage,
    })
}

impl<'text> Arguments<'text> {
    /// Checks the words typed after a command's name. The error is the reply to give the player:
    /// the usage, and for a word that is not what its argument is, which one.
    pub(crate) fn parse(root: &CommandSpec, words: &[&'text str]) -> Result<Self, String> {
        let Reached {
            node: spec,
            path: subcommand,
            used,
            usage,
        } = descend(root, words.len(), |index| words[index])?;
        let words = &words[used..];
        let required = spec
            .arguments
            .iter()
            .filter(|argument| !argument.optional)
            .count();
        let takes_rest = spec
            .arguments
            .last()
            .is_some_and(|argument| argument.kind == ArgumentKind::Rest);
        if words.len() < required || (!takes_rest && words.len() > spec.arguments.len()) {
            return Err(format!("usage: {}", usage));
        }
        let mut values = Vec::with_capacity(spec.arguments.len());
        for (position, argument) in spec.arguments.iter().enumerate() {
            let Some(&word) = words.get(position) else {
                values.push(Value::Absent);
                continue;
            };
            let value = match argument.kind {
                ArgumentKind::Rest => Some(Value::Rest(words[position..].to_vec())),
                kind => typed_word(kind, word),
            };
            let Some(value) = value else {
                return Err(format!(
                    "usage: {}; {} must be {}",
                    usage,
                    argument.name.to_uppercase(),
                    argument.kind.description()
                ));
            };
            values.push(value);
        }
        Ok(Self {
            values,
            subcommand,
            usage,
        })
    }

    /// As [`Arguments::parse`], for the words of a line with holes in it.
    pub(crate) fn from_items(root: &CommandSpec, items: &'text [Item]) -> Result<Self, String> {
        // (a word that names a subcommand is matched by its text, whether a hole gave it or it was typed)
        let Reached {
            node: spec,
            path: subcommand,
            used,
            usage,
        } = descend(root, items.len(), |index| items[index].text.as_str())?;
        let items = &items[used..];
        let required = spec
            .arguments
            .iter()
            .filter(|argument| !argument.optional)
            .count();
        let takes_rest = spec
            .arguments
            .last()
            .is_some_and(|argument| argument.kind == ArgumentKind::Rest);
        if items.len() < required || (!takes_rest && items.len() > spec.arguments.len()) {
            return Err(format!("usage: {}", usage));
        }
        let mut values = Vec::with_capacity(spec.arguments.len());
        for (position, argument) in spec.arguments.iter().enumerate() {
            let Some(item) = items.get(position) else {
                values.push(Value::Absent);
                continue;
            };
            let name = argument.name.to_uppercase();
            if argument.kind == ArgumentKind::Rest {
                // what the holes gave is pasted as text, and a result with blanks in it is more words
                let words: Vec<&str> = items[position..]
                    .iter()
                    .flat_map(|item| item.text.split_whitespace())
                    .collect();
                if words.is_empty() && !argument.optional {
                    return Err(format!("usage: {}", usage));
                }
                values.push(Value::Rest(words));
                continue;
            }
            let value = if !item.has_hole {
                typed_word(argument.kind, &item.text).ok_or_else(|| {
                    format!(
                        "usage: {}; {name} must be {}",
                        usage,
                        argument.kind.description()
                    )
                })?
            } else if let Some(given) = &item.whole {
                typed_value(argument.kind, given, &item.text).ok_or_else(|| {
                    // (a word with a value and no hole is a value a script called the command with)
                    let hole = item
                        .first_hole
                        .map_or_else(|| "the call".to_owned(), |hole| hole.to_string());
                    format!(
                        "usage: {}; {name} must be {}, and {hole} gave {}",
                        usage,
                        argument.kind.description(),
                        what_was_given(argument.kind, given)
                    )
                })?
            } else {
                return Err(format!(
                    "usage: {}; {name} is made of text and a hole, and only the argument that takes the rest can be",
                    usage
                ));
            };
            values.push(value);
        }
        Ok(Self {
            values,
            subcommand,
            usage,
        })
    }

    /// Every way to type what the call ended at, for a handler that must refuse what the spec cannot: `/ship distance [SIMULATE]
    /// [UNLOAD]`.
    pub fn usage(&self) -> &str {
        &self.usage
    }

    /// The names of the subcommands the call went down, in order: empty for a command without subcommands and for one typed
    /// alone. The positions of the getters below count the arguments of the node it ended at.
    pub fn subcommand(&self) -> &[&'static str] {
        &self.subcommand
    }

    /// Whether the argument was typed (always true for a required one).
    pub fn present(&self, position: usize) -> bool {
        !matches!(self.values[position], Value::Absent)
    }

    pub fn word(&self, position: usize) -> &'text str {
        match self.values[position] {
            Value::Word(word) => word,
            ref other => panic!("argument {position} is not a word that was typed: {other:?}"),
        }
    }

    pub fn number(&self, position: usize) -> f64 {
        match self.values[position] {
            Value::Number(number) => number,
            ref other => panic!("argument {position} is not a number that was typed: {other:?}"),
        }
    }

    pub fn integer(&self, position: usize) -> i64 {
        match self.values[position] {
            Value::Integer(number) => number,
            ref other => {
                panic!("argument {position} is not a whole number that was typed: {other:?}")
            }
        }
    }

    pub fn identifier(&self, position: usize) -> &NamespacedId {
        match &self.values[position] {
            Value::Identifier(identifier) => identifier,
            other => panic!("argument {position} is not an identifier that was typed: {other:?}"),
        }
    }

    /// The words of a `Rest` argument; none if it was left out.
    pub fn rest(&self, position: usize) -> &[&'text str] {
        match &self.values[position] {
            Value::Rest(words) => words,
            Value::Absent => &[],
            other => panic!("argument {position} is not a rest argument: {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> CommandSpec {
        CommandSpec::new("go", "goes somewhere")
            .argument(Argument::number("x"))
            .argument(Argument::integer("count"))
            .argument(Argument::identifier("block").optional())
            .argument(Argument::rest("notes").optional())
    }

    #[test]
    fn the_usage_is_made_from_the_arguments() {
        assert_eq!(spec().usage(), "/go X COUNT [BLOCK] [NOTES...]");
        assert_eq!(CommandSpec::new("fly", "flies").usage(), "/fly");
        let word = CommandSpec::new("say", "").argument(Argument::word("what"));
        assert_eq!(word.usage(), "/say WHAT");
    }

    #[test]
    fn typed_words_become_values() {
        let arguments = Arguments::parse(&spec(), &["-2.5", "7", "a:b", "and", "more"]).unwrap();
        assert_eq!(arguments.number(0), -2.5);
        assert_eq!(arguments.integer(1), 7);
        assert_eq!(arguments.identifier(2).to_string(), "a:b");
        assert_eq!(arguments.rest(3), ["and", "more"]);
        let fewer = Arguments::parse(&spec(), &["1", "2"]).unwrap();
        assert!(!fewer.present(2) && !fewer.present(3));
        assert!(fewer.rest(3).is_empty());
    }

    #[test]
    fn a_call_with_too_few_or_too_many_words_is_answered_with_the_usage() {
        let usage = "usage: /go X COUNT [BLOCK] [NOTES...]";
        assert_eq!(Arguments::parse(&spec(), &[]).unwrap_err(), usage);
        assert_eq!(Arguments::parse(&spec(), &["1"]).unwrap_err(), usage);
        let fixed = CommandSpec::new("tp", "").argument(Argument::number("x"));
        assert_eq!(
            Arguments::parse(&fixed, &["1", "2"]).unwrap_err(),
            "usage: /tp X"
        );
    }

    #[test]
    fn a_word_that_is_not_what_its_argument_is_says_which_argument() {
        let wrong = |words: &[&str]| Arguments::parse(&spec(), words).unwrap_err();
        assert_eq!(
            wrong(&["x", "1"]),
            "usage: /go X COUNT [BLOCK] [NOTES...]; X must be a number"
        );
        for not_finite in ["nan", "inf", "-inf"] {
            assert!(wrong(&[not_finite, "1"]).ends_with("X must be a number"));
        }
        assert!(wrong(&["1", "1.5"]).ends_with("COUNT must be a whole number"));
        assert!(
            wrong(&["1", "2", "lamp"]).ends_with("BLOCK must be an identifier like namespace:name")
        );
    }

    fn whole(value: CommandValue) -> Item {
        Item {
            text: value.to_text(),
            has_hole: true,
            whole: Some(value),
            first_hole: None,
            typed_start: 0,
        }
    }

    fn text_item(text: &str) -> Item {
        Item {
            text: text.to_owned(),
            has_hole: false,
            whole: None,
            first_hole: None,
            typed_start: 0,
        }
    }

    #[test]
    fn a_value_fills_an_argument_of_its_kind_and_no_other() {
        let text = |text: &str| CommandValue::Text(text.to_owned());
        let spec = |argument: Argument| CommandSpec::new("c", "").argument(argument);
        let accepts = |argument: Argument, value: CommandValue| {
            spec(argument).parse_items(&[whole(value)]).is_ok()
        };
        // a number takes a whole number and a finite one, never a truth value or a text that reads as one
        assert!(accepts(Argument::number("n"), CommandValue::Integer(-3)));
        assert!(accepts(Argument::number("n"), CommandValue::Float(0.25)));
        assert!(!accepts(
            Argument::number("n"),
            CommandValue::Float(f64::NAN)
        ));
        assert!(!accepts(
            Argument::number("n"),
            CommandValue::Float(f64::INFINITY)
        ));
        assert!(!accepts(Argument::number("n"), CommandValue::Bool(true)));
        assert!(!accepts(Argument::number("n"), text("5")));
        assert!(!accepts(Argument::number("n"), CommandValue::None));
        // a whole number takes a whole number, and not 2.0
        assert!(accepts(Argument::integer("n"), CommandValue::Integer(7)));
        assert!(!accepts(Argument::integer("n"), CommandValue::Float(2.0)));
        assert!(!accepts(Argument::integer("n"), text("7")));
        // a word takes text with no blank and no control character, and something in it
        assert!(accepts(Argument::word("w"), text("a:b?")));
        for bad in ["", "a b", "a\tb", "a\u{7}b", " "] {
            assert!(!accepts(Argument::word("w"), text(bad)), "{bad:?}");
        }
        assert!(!accepts(Argument::word("w"), CommandValue::Integer(1)));
        // an identifier takes text that is one
        assert!(accepts(Argument::identifier("i"), text("a:b")));
        assert!(!accepts(Argument::identifier("i"), text("ab")));
        assert!(!accepts(
            Argument::identifier("i"),
            CommandValue::Integer(1)
        ));
        // typed text is read as it always was
        assert!(
            spec(Argument::number("n"))
                .parse_items(&[text_item("2.5")])
                .is_ok()
        );
        assert!(
            spec(Argument::number("n"))
                .parse_items(&[text_item("two")])
                .is_err()
        );
    }

    #[test]
    fn the_words_of_the_rest_are_the_words_of_all_that_remains_holes_included() {
        let spec = CommandSpec::new("c", "")
            .argument(Argument::word("first"))
            .argument(Argument::rest("rest").optional());
        let items = [
            text_item("a"),
            text_item("b"),
            whole(CommandValue::Text("c d".to_owned())),
            whole(CommandValue::Integer(5)),
        ];
        let arguments = spec.parse_items(&items).unwrap();
        assert_eq!(arguments.word(0), "a");
        assert_eq!(arguments.rest(1), ["b", "c", "d", "5"]);
    }

    #[test]
    #[should_panic(expected = "nothing can follow a rest argument")]
    fn nothing_can_follow_a_rest_argument() {
        let _ = CommandSpec::new("a", "")
            .argument(Argument::rest("all"))
            .argument(Argument::word("more"));
    }

    #[test]
    #[should_panic(expected = "a required argument cannot follow an optional one")]
    fn a_required_argument_cannot_follow_an_optional_one() {
        let _ = CommandSpec::new("a", "")
            .argument(Argument::word("first").optional())
            .argument(Argument::word("second"));
    }

    fn tree() -> CommandSpec {
        CommandSpec::new("level", "which level you are in")
            .class(CommandClass::Read)
            .runs_alone()
            .subcommand(CommandSpec::new("list", "lists them"))
            .subcommand(
                CommandSpec::new("go", "moves you")
                    .class(CommandClass::Change)
                    .argument(Argument::word("name")),
            )
    }

    #[test]
    fn the_usage_of_a_tree_is_every_way_to_type_it() {
        assert_eq!(tree().usage(), "/level, /level list, /level go NAME");
        let not_alone = CommandSpec::new("pen", "")
            .subcommand(CommandSpec::new("up", ""))
            .subcommand(CommandSpec::new("down", "").argument(Argument::number("by").optional()));
        assert_eq!(not_alone.usage(), "/pen up, /pen down [BY]");
        assert_eq!(not_alone.listing(), "/pen up|down");
        assert_eq!(tree().listing(), "/level [list|go]");
        // a command without subcommands lists as it is typed
        assert_eq!(spec().listing(), spec().usage());
    }

    #[test]
    fn describe_walks_down_the_words_and_says_a_line_for_the_node_and_one_for_each_below() {
        assert_eq!(
            tree().describe(&[]).unwrap(),
            [
                "/level [list|go]: which level you are in",
                "/level list: lists them",
                "/level go NAME: moves you",
            ]
        );
        assert_eq!(
            tree().describe(&["go"]).unwrap(),
            ["/level go NAME: moves you"]
        );
        assert_eq!(
            tree().describe(&["list"]).unwrap(),
            ["/level list: lists them"]
        );
        assert_eq!(tree().describe(&["fly"]), None);
        assert_eq!(tree().describe(&["go", "x"]), None);
    }

    #[test]
    fn a_subcommand_takes_the_class_of_the_command_above_it_unless_it_has_its_own() {
        let ids: Vec<(String, Option<CommandClass>, bool)> = tree()
            .nodes("game")
            .into_iter()
            .map(|node| (node.id.to_string(), node.class, node.runs))
            .collect();
        assert_eq!(
            ids,
            [
                ("game:level".to_owned(), Some(CommandClass::Read), true),
                ("game:level.list".to_owned(), Some(CommandClass::Read), true),
                ("game:level.go".to_owned(), Some(CommandClass::Change), true),
            ]
        );
        // a command with no class anywhere says so, and one with subcommands that does not run alone does not run
        let loose = CommandSpec::new("pen", "").subcommand(CommandSpec::new("up", ""));
        let nodes = loose.nodes("game");
        assert_eq!(nodes[0].class, None);
        assert!(!nodes[0].runs);
        assert!(nodes[1].runs);
        let id = &nodes[1].id;
        assert_eq!(
            (id.pack(), id.path()),
            ("game", ["pen".to_owned(), "up".to_owned()].as_slice())
        );
    }

    #[test]
    fn the_names_of_the_classes_are_the_four_of_the_spec() {
        let names: Vec<&str> = [
            CommandClass::Read,
            CommandClass::Change,
            CommandClass::Permission,
            CommandClass::Automation,
        ]
        .into_iter()
        .map(CommandClass::name)
        .collect();
        assert_eq!(names, ["read", "change", "permission", "automation"]);
    }

    #[test]
    fn the_words_go_down_the_tree_and_the_arguments_are_those_of_the_node_reached() {
        let go = Arguments::parse(&tree(), &["go", "moon"]).unwrap();
        assert_eq!(go.subcommand(), ["go"]);
        assert_eq!(go.word(0), "moon");
        assert_eq!(go.usage(), "/level go NAME");
        let bare = Arguments::parse(&tree(), &[]).unwrap();
        assert_eq!(bare.subcommand(), [] as [&str; 0]);
        assert_eq!(bare.usage(), "/level, /level list, /level go NAME");
        assert_eq!(
            Arguments::parse(&tree(), &["list"]).unwrap().subcommand(),
            ["list"]
        );
        // a word that is no subcommand is answered with the usage of the node it followed; a node that was reached and not
        // given what it takes, with its own
        let wrong = |words: &[&str]| Arguments::parse(&tree(), words).unwrap_err();
        assert_eq!(
            wrong(&["fly"]),
            "usage: /level, /level list, /level go NAME"
        );
        assert_eq!(wrong(&["go"]), "usage: /level go NAME");
        assert_eq!(wrong(&["go", "a", "b"]), "usage: /level go NAME");
        assert_eq!(wrong(&["list", "x"]), "usage: /level list");
    }

    #[test]
    fn a_word_that_a_hole_gave_can_name_the_subcommand() {
        let items = [
            Item {
                text: "go".to_owned(),
                has_hole: true,
                whole: Some(CommandValue::Text("go".to_owned())),
                first_hole: None,
                typed_start: 0,
            },
            text_item("moon"),
        ];
        let arguments = tree().parse_items(&items).unwrap();
        assert_eq!(arguments.subcommand(), ["go"]);
        assert_eq!(arguments.word(0), "moon");
    }

    #[test]
    #[should_panic(expected = "a command has arguments or subcommands, not both")]
    fn a_command_with_arguments_cannot_get_subcommands() {
        let _ = CommandSpec::new("a", "")
            .argument(Argument::word("x"))
            .subcommand(CommandSpec::new("b", ""));
    }

    #[test]
    #[should_panic(expected = "a command has arguments or subcommands, not both")]
    fn a_command_with_subcommands_cannot_get_arguments() {
        let _ = CommandSpec::new("a", "")
            .subcommand(CommandSpec::new("b", ""))
            .argument(Argument::word("x"));
    }

    #[test]
    #[should_panic(expected = "is not a lowercase identifier")]
    fn a_subcommand_is_named_by_a_clean_lowercase_identifier() {
        let _ = CommandSpec::new("a", "").subcommand(CommandSpec::new("Go-Now", ""));
    }

    #[test]
    #[should_panic(expected = "two subcommands are called go")]
    fn two_subcommands_cannot_have_one_name() {
        let _ = CommandSpec::new("a", "")
            .subcommand(CommandSpec::new("go", ""))
            .subcommand(CommandSpec::new("go", ""));
    }

    #[test]
    fn a_word_that_is_not_what_its_argument_is_says_so_after_the_usage_of_its_node() {
        let spec = CommandSpec::new("zone", "")
            .subcommand(CommandSpec::new("add", "").argument(Argument::integer("n")))
            .subcommand(CommandSpec::new("drop", ""));
        let expected = "usage: /zone add N; N must be a whole number";
        assert_eq!(
            Arguments::parse(&spec, &["add", "x"]).unwrap_err(),
            expected
        );
        // (and the same for a line with holes in it)
        assert_eq!(
            spec.parse_items(&[text_item("add"), text_item("x")])
                .unwrap_err(),
            expected
        );
    }

    #[test]
    fn a_choice_is_shown_as_its_words_and_takes_one_of_them_and_nothing_else() {
        let spec = CommandSpec::new("c", "")
            .argument(Argument::choice("state", &["on", "off"]))
            .argument(Argument::choice("what", &["all"]).optional());
        assert_eq!(spec.usage(), "/c on|off [all]");
        let arguments = Arguments::parse(&spec, &["off", "all"]).unwrap();
        assert_eq!(arguments.word(0), "off");
        assert!(arguments.present(1));
        assert!(!Arguments::parse(&spec, &["on"]).unwrap().present(1));
        assert_eq!(
            Arguments::parse(&spec, &["maybe"]).unwrap_err(),
            "usage: /c on|off [all]; STATE must be on or off"
        );
        assert_eq!(
            Arguments::parse(&spec, &["On"]).unwrap_err(),
            "usage: /c on|off [all]; STATE must be on or off"
        );
        assert_eq!(
            Arguments::parse(&spec, &["on", "some"]).unwrap_err(),
            "usage: /c on|off [all]; WHAT must be all"
        );
        let three = CommandSpec::new("c", "").argument(Argument::choice("n", &["a", "b", "c"]));
        assert!(
            Arguments::parse(&three, &["d"])
                .unwrap_err()
                .ends_with("N must be a, b or c")
        );
        // what a hole gave fills it if it is one of the words as text, and nothing else does
        let one = CommandSpec::new("c", "").argument(Argument::choice("state", &["on", "off"]));
        let text = |text: &str| CommandValue::Text(text.to_owned());
        assert!(one.parse_items(&[whole(text("on"))]).is_ok());
        let from_a_hole = |value| Item {
            first_hole: Some(line_language::HoleName {
                number: 1,
                column: 3,
            }),
            ..whole(value)
        };
        assert!(
            one.parse_items(&[from_a_hole(text("dim"))])
                .unwrap_err()
                .ends_with(
                    "STATE must be on or off, and hole 1 (at character 3) gave another word"
                )
        );
        // a value with no hole to name is one that code called the command with
        assert!(
            one.parse_items(&[whole(text("dim"))])
                .unwrap_err()
                .ends_with("STATE must be on or off, and the call gave another word")
        );
        assert!(one.parse_items(&[whole(CommandValue::Bool(true))]).is_err());
    }

    #[test]
    fn a_command_can_say_its_forms_by_hand_and_still_checks_by_its_arguments() {
        let spec = CommandSpec::new("tp", "goes")
            .argument(Argument::word("where").optional())
            .argument(Argument::rest("numbers").optional())
            .shown_as(&["", "X Y Z", "PLACE"]);
        assert_eq!(spec.usage(), "/tp, /tp X Y Z, /tp PLACE");
        // a list of commands shows the arguments, which is the short form
        assert_eq!(spec.listing(), "/tp [WHERE] [NUMBERS...]");
        assert_eq!(
            spec.describe(&[]).unwrap(),
            ["/tp, /tp X Y Z, /tp PLACE: goes"]
        );
        let arguments = Arguments::parse(&spec, &["1", "2", "3"]).unwrap();
        assert_eq!(arguments.usage(), "/tp, /tp X Y Z, /tp PLACE");
        assert_eq!(arguments.word(0), "1");
        assert_eq!(arguments.rest(1), ["2", "3"]);
    }

    #[test]
    #[should_panic(expected = "only a command without subcommands says its forms by hand")]
    fn a_command_with_subcommands_cannot_say_its_forms_by_hand() {
        let _ = CommandSpec::new("a", "")
            .subcommand(CommandSpec::new("b", ""))
            .shown_as(&["x"]);
    }
}
