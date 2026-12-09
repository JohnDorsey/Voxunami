# What every script session starts with: `commands`, the server's commands as functions, and the results they give
# (docs/specs/scripting-spec.md S14, docs/specs/scripting-data-review.md D7). The lines that fill `commands` in are
# written from the command tree when the server starts and follow this text.
#
# A name that begins with an underscore is the server's own. `_run_command`, `_describe` and `_calling_player` are answered
# by the server, which checks the permission of the one running the script on every command, so reaching for them gains
# nothing.


class CommandResult:
    """What a command called from code gives: a CommandSuccess or a CommandFailure. `ok` says which."""

    def __init__(self, command, message):
        self.command = command
        self.message = message


class CommandSuccess(CommandResult):
    """The command did what was asked. `value` is what it gave, or None; `message` is what it said."""

    ok = True

    def __init__(self, command, message, value):
        CommandResult.__init__(self, command, message)
        self.value = value

    def unwrap(self):
        return self.value

    def unwrap_or(self, default):
        return self.value

    def __str__(self):
        if self.value is None:
            return self.message
        return str(self.value)

    def __repr__(self):
        if self.value is None:
            return type(self).__name__ + '()'
        return type(self).__name__ + '(value=' + repr(self.value) + ')'


class CommandFailure(CommandResult):
    """The command did not do what was asked: `reason` is an identifier such as `engine:not_permitted`, `message` the
    words. It has no value, and using it as a success raises: as text, as a truth, or by `unwrap`."""

    ok = False

    def __init__(self, command, message, reason):
        CommandResult.__init__(self, command, message)
        self.reason = reason

    def _refuse(self):
        raise RuntimeError(self.reason + ': ' + self.message)

    def unwrap(self):
        self._refuse()

    def unwrap_or(self, default):
        return default

    def __str__(self):
        self._refuse()

    def __bool__(self):
        self._refuse()

    def __repr__(self):
        return type(self).__name__ + '(reason=' + repr(self.reason) + ', message=' + repr(self.message) + ')'


# Each command has result classes of its own (`TpSuccess`, `ShipPushFailure`), made when it is first called.
_result_classes = {}


def _result_classes_of(path):
    classes = _result_classes.get(path)
    if classes is None:
        name = ''.join([word[:1].upper() + word[1:] for word in path.replace('_', ' ').split()])
        classes = (type(name + 'Success', (CommandSuccess,), {}), type(name + 'Failure', (CommandFailure,), {}))
        _result_classes[path] = classes
    return classes


class _Group:
    """A command that only holds others."""

    def __init__(self, path):
        self._path = path

    def __repr__(self):
        return '.'.join(['commands'] + self._path.split())


class _Command(_Group):
    """A command that can be called, whether or not it holds others too."""

    def __call__(self, *arguments, **keywords):
        ok, value, message, reason = _run_command(self._path, *arguments, **keywords)
        success, failure = _result_classes_of(self._path)
        if ok:
            return success(self._path, message, value)
        return failure(self._path, message, reason)


def get_calling_player():
    """The player whose line this is: whoever typed it. For the console it is CONSOLE_PLAYER."""
    return _calling_player()


def _hole_value(value):
    """What a value that is no plain data is worth where a line needs a value (a `{>}` hole)."""
    if isinstance(value, CommandResult):
        given = value.unwrap()
        if given is None:
            return value.message
        return given
    return str(value)


# --- help

_OVERVIEW = [
    'server: the server and what is in it: help(server)',
    'get_calling_player(): the player whose line this is: help(get_calling_player())',
    'CONSOLE_PLAYER, OWNERLESS_BLOCK_PLAYER: the console, and a block with no owner, as players: help(CONSOLE_PLAYER)',
    "commands: the server's commands as functions: help(commands), help(commands.NAME)",
    'help(thing): what a thing the server gives has',
]

_SUCCESS = [
    "a command's success has:",
    '  ok: True',
    '  value: what the command gave, or None',
    '  message: what it said',
    '  command: the command that was called',
    '  unwrap(), unwrap_or(default): the value',
]

_SHARED_VARIABLES = [
    'server.shared_variables has:',
    '  get_all(): the shared variables you own or may use',
    '  get_by_name(name): the one of a name',
    '  create(name, value): a new one, which is yours',
]

_SHARED_VARIABLE = [
    'a shared variable has:',
    '  name, and owner: the player who owns it (CONSOLE_PLAYER for the console)',
    '  get(): a copy of its value',
    '  set(value)',
    '  change(function): writes what the function makes of the value, and gives it',
    '  delete(): for its owner',
    'who else may read, write or share it: /help shared_variable',
]

_SHARED_FUNCTIONS = [
    'server.shared_functions has:',
    '  get_all(): the shared functions you own or may use',
    '  get_by_name(name): the one of a name',
    '  create(name): shares the definition of name that you saved on a line of its own; the function is yours',
]

_SHARED_FUNCTION = [
    'a shared function has:',
    '  name, and owner: the player who owns it (CONSOLE_PLAYER for the console)',
    '  (arguments...): runs it, in a session of its own, as you',
    '  get_source(): its source',
    '  update_shared_copy(): takes your definition of the same name instead',
    '  delete_shared_copy(): for its owner',
    'who else may call it: /help shared_function',
]

_FAILURE = [
    "a command's failure has:",
    '  ok: False',
    '  reason: why, as an identifier such as engine:not_permitted',
    '  message: why, in words',
    '  command: the command that was called',
    '  unwrap_or(default): the default; unwrap(), and using it as a success, raise',
]


def help(*things):
    """Prints what a thing the server gives a script has: help(), help(get_calling_player()), help(server.ships)."""
    if len(things) > 1:
        raise TypeError('help() takes one thing')
    if not things:
        lines = _OVERVIEW
    elif isinstance(things[0], _Group):
        # what a command is and how it is called is what /help says of it
        ok, value, message, reason = _run_command('help', *things[0]._path.split())
        if not ok:
            print(message)
        return
    elif isinstance(things[0], CommandSuccess):
        lines = _SUCCESS
    elif isinstance(things[0], CommandFailure):
        lines = _FAILURE
    elif isinstance(things[0], _SharedVariables):
        lines = _SHARED_VARIABLES
    elif isinstance(things[0], _SharedVariable):
        lines = _SHARED_VARIABLE
    elif isinstance(things[0], _SharedFunctions):
        lines = _SHARED_FUNCTIONS
    elif isinstance(things[0], _SharedFunction):
        lines = _SHARED_FUNCTION
    elif isinstance(things[0], _Screens):
        lines = _SCREENS
    elif isinstance(things[0], _Screen):
        lines = _SCREEN
    else:
        try:
            lines = _describe(things[0])
        except TypeError:
            lines = [
                'help() knows what the server gives a script (server, get_calling_player(), commands and what they hold); this is of type '
                + type(things[0]).__name__
            ]
    for line in lines:
        print(line)


commands = _Group('')


def _add_command(path, kind):
    words = path.split()
    parent = commands
    for word in words[:-1]:
        parent = getattr(parent, word)
    setattr(parent, words[-1], kind(path))


