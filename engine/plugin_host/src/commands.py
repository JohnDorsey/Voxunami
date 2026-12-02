# What every script session starts with: `commands`, the server's commands as functions, and the results they give
# (docs/specs/scripting-spec.md S14, docs/specs/scripting-data-review.md D7). The lines that fill `commands` in are
# written from the command tree when the server starts and follow this text.
#
# A name that begins with an underscore is the server's own. `_run_command` is answered by the server, which checks the
# permission of the one running the script on every call, so reaching for it gains nothing.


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


def _hole_value(value):
    """What a value that is no plain data is worth where a line needs a value (a `{>}` hole)."""
    if isinstance(value, CommandResult):
        given = value.unwrap()
        if given is None:
            return value.message
        return given
    return str(value)


commands = _Group('')


def _add_command(path, kind):
    words = path.split()
    parent = commands
    for word in words[:-1]:
        parent = getattr(parent, word)
    setattr(parent, words[-1], kind(path))


