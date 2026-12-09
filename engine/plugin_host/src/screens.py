
# --- screens (docs/specs/screens-spec.md): `server.screens`, and the screens it gives. The server holds each screen, its
# values and which button may do what; the functions of your own buttons stay here, in your session. The functions named
# `_screen_...` that the server answers check whose screen it is, so reaching for them gains nothing.

_SCREENS = [
    'server.screens: screens a script shows a player',
    '  show(player, tree, actions={}, values={}): shows one; the tree is dictionaries or the name of a screen of a pack,',
    '    actions says which function each',
    '    button runs, and values fills in {"value": name}',
    '  get_all(): the screens you have up',
]
_SCREEN = [
    'a screen: set(name=value) changes what it shows, replace(tree) what it is made of, close() takes it down,',
    '  is_open() says whether it is still up; viewer is who sees it and owner whose it is',
]


class Screen:
    """A screen a script shows a player: set(name=value) changes what it shows, replace(tree) what it is made of, close()
    takes it down and is_open() says whether it is still up."""

    def __init__(self, number, viewer, owner):
        self.viewer = viewer
        self.owner = owner
        self._number = number

    def set(self, **values):
        _screen_set(self._number, values)

    def replace(self, tree):
        _screen_replace(self._number, tree)

    def close(self):
        _screen_close(self._number)

    def is_open(self):
        return _screen_is_open(self._number)

    def __repr__(self):
        return 'Screen(' + str(self._number) + ')'

    def __eq__(self, other):
        return isinstance(other, _Screen) and self._number == other._number

    def __hash__(self):
        return hash(self._number)


# (a script may bind the name `Screen` to something else; the server's own goes by this one)
_Screen = Screen

# the functions behind the buttons of the screens this session has shown, by the number of the screen
_screen_wired = {}


class _Screens:
    """`server.screens`."""

    def show(self, player, tree, actions={}, values={}):
        wired = {}
        bound = []
        for name, function in actions.items():
            if type(function) is _SharedFunction:
                bound.append([name, function.name, function._serial])
            else:
                bound.append([name, None, None])
            wired[name] = function
        number, viewer, owner = _screen_show(player, tree, bound, values)
        # what is behind screens that have gone is let go
        still_up = [found[0] for found in _screen_all()]
        for old in list(_screen_wired):
            if old not in still_up:
                _screen_wired.pop(old)
        screen = _Screen(number, viewer, owner)
        _screen_wired[number] = (screen, wired)
        return screen

    def get_all(self):
        return [_Screen(*found) for found in _screen_all()]

    def __repr__(self):
        return 'server.screens'


_screens = _Screens()
_Screens._held = _screens


def _screen_press(number, action):
    """What a press of a button of your own screen runs."""
    kept = _screen_wired.get(number)
    if kept is None:
        raise LookupError('the function of that button is not there any more: show the screen again')
    screen, wired = kept
    result = wired[action](screen)
    # (a command's failure is quiet by itself: one a button gives back is said)
    if isinstance(result, CommandFailure):
        print('that button did not work: ' + result.message)
