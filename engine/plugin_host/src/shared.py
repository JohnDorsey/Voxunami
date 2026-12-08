# What every script session has of shared variables (docs/specs/scripting-sharing-review.md): `server.shared_variables`,
# which is `_shared_variables` below, and the variables it gives. The values are the server's; every `get` and `set` asks
# it, which checks what the one running the script may do. The functions named `_shared_...` are answered by the server,
# so reaching for them gains nothing.

_NOT_ITS_VALUE = 'a shared variable is not its value: get() reads it'


class SharedVariable:
    """A variable the server keeps for scripts to share: get() reads it, set(value) writes it, change(function) writes
    what the function makes of it, and may(player, verb) says whether a player's own grants let them 'read', 'write' or
    'share' it."""

    def __init__(self, name, serial, owner):
        self.name = name
        self.owner = owner
        self._serial = serial

    def get(self):
        return _shared_get(self.name, self._serial)

    def set(self, value):
        _shared_set(self.name, self._serial, value)

    def change(self, function):
        value = function(self.get())
        self.set(value)
        return value

    def delete(self):
        _shared_delete(self.name, self._serial)

    def may(self, player, verb):
        return _shared_may(self.name, self._serial, player, verb)

    def __repr__(self):
        return 'SharedVariable(' + repr(self.name) + ')'

    def __eq__(self, other):
        if isinstance(other, _SharedVariable):
            return self._serial == other._serial
        if isinstance(other, (bool, int, float, str, bytes, list, tuple, dict, set, frozenset)):
            raise TypeError(_NOT_ITS_VALUE)
        return False

    def __hash__(self):
        return hash(self._serial)

    def __bool__(self):
        raise TypeError(_NOT_ITS_VALUE)

    def __str__(self):
        raise TypeError(_NOT_ITS_VALUE)


# (a script may bind the name `SharedVariable` to something else; the server's own goes by this one)
_SharedVariable = SharedVariable


class _SharedVariables:
    """`server.shared_variables`."""

    def get_all(self):
        return [_SharedVariable(*found) for found in _shared_all()]

    def get_by_name(self, name):
        return _SharedVariable(*_shared_find(name))

    def create(self, name, value):
        return _SharedVariable(*_shared_create(name, value))

    def __repr__(self):
        return 'server.shared_variables'


_shared_variables = _SharedVariables()
# (held here too, so that a script that binds the name above anew does not take the server's object away)
_SharedVariables._held = _shared_variables


def _shared_again(name, serial, owner_key):
    """A variable a saved session held, made again. Its owner is the player of the key the record kept; the server needs
    nothing but the key to say who that is, and that is all it is asked while a record comes back."""
    return _SharedVariable(name, serial, _shared_owner(owner_key))


def _shared_kept(value, bound_to):
    """The statement that binds `bound_to` to `value` again, for the session's record; None if there is none."""
    if value is _shared_variables:
        return bound_to + ' = _shared_variables'
    if value is _shared_functions:
        return bound_to + ' = _shared_functions'
    if type(value) is _SharedFunction and type(value.name) is str and type(value._serial) is int:
        arguments = repr(value.name) + ', ' + repr(value._serial) + ', ' + repr(value.owner.key)
        return bound_to + ' = _function_again(' + arguments + ')'
    if type(value) is _SharedVariable and type(value.name) is str and type(value._serial) is int:
        arguments = repr(value.name) + ', ' + repr(value._serial) + ', ' + repr(value.owner.key)
        return bound_to + ' = _shared_again(' + arguments + ')'
    return None


# --- shared functions (docs/specs/scripting-functions-review.md): `server.shared_functions`, and the functions it gives.
# The source of each is the server's; a call runs it, in a session of its own, as the one who calls.

class SharedFunction:
    """A function the server keeps for scripts to share: call it as a function (positional arguments), read its source with
    get_source(), ask is_marked() whether it runs with its owner's power, and for who may, update_shared_copy() and
    delete_shared_copy()."""

    def __init__(self, name, serial, owner):
        self.name = name
        self.owner = owner
        self._serial = serial

    def __call__(self, *arguments):
        return _function_call(self.name, self._serial, list(arguments))

    def get_source(self):
        return _function_source(self.name, self._serial)

    def is_marked(self):
        return _function_marked(self.name, self._serial)

    def update_shared_copy(self):
        _function_update(self.name, self._serial)

    def delete_shared_copy(self):
        _function_delete(self.name, self._serial)

    def __repr__(self):
        return 'SharedFunction(' + repr(self.name) + ')'

    def __eq__(self, other):
        return isinstance(other, _SharedFunction) and self._serial == other._serial

    def __hash__(self):
        return hash(self._serial)


# (a script may bind the name `SharedFunction` to something else; the server's own goes by this one)
_SharedFunction = SharedFunction


class _SharedFunctions:
    """`server.shared_functions`."""

    def get_all(self):
        return [_SharedFunction(*found) for found in _function_all()]

    def get_by_name(self, name):
        return _SharedFunction(*_function_find(name))

    def create(self, name):
        return _SharedFunction(*_function_create(name))

    def __repr__(self):
        return 'server.shared_functions'


_shared_functions = _SharedFunctions()
_SharedFunctions._held = _shared_functions


def _function_again(name, serial, owner_key):
    """A function a saved session held, made again: its owner is the player of the key the record kept."""
    return _SharedFunction(name, serial, _shared_owner(owner_key))
