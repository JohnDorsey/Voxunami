# What every script session has of shared variables (docs/specs/scripting-sharing-review.md): `server.shared_variables`,
# which is `_shared_variables` below, and the variables it gives. The values are the server's; every `get` and `set` asks
# it, which checks what the one running the script may do. The functions named `_shared_...` are answered by the server,
# so reaching for them gains nothing.

_NOT_ITS_VALUE = 'a shared variable is not its value: get() reads it'


class SharedVariable:
    """A variable the server keeps for scripts to share: get() reads it, set(value) writes it, change(function) writes
    what the function makes of it."""

    def __init__(self, name, serial, owner_key):
        self.name = name
        self.owner_key = owner_key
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
    """A variable a saved session held, made without asking the server anything."""
    return _SharedVariable(name, serial, owner_key)


def _shared_kept(value, bound_to):
    """The statement that binds `bound_to` to `value` again, for the session's record; None if there is none."""
    if value is _shared_variables:
        return bound_to + ' = _shared_variables'
    if type(value) is _SharedVariable and type(value.name) is str and type(value._serial) is int:
        arguments = repr(value.name) + ', ' + repr(value._serial) + ', ' + repr(value.owner_key)
        return bound_to + ' = _shared_again(' + arguments + ')'
    return None
