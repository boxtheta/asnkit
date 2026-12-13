# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: MIT

"""How deep a value may be nested, as the runtimes for Rust and the JVM
have it: 128 levels below the type that is encoded or decoded, each
SEQUENCE, SET, CHOICE, SEQUENCE OF and SET OF, and what is in them, a
level, but a reference to a type, which is the type it refers to.
What is deeper is an error, of the data when it is decoded and of the
value when it is encoded.

A type is compiled into objects that call each other, and do not tell
each other how deep they are. Counting each level in each of them takes
long, and the types are compiled twice for it, the second time only
when needed:

- As they are first, only some of the types count, and only how deep
  what is in them may be at most, as `limit()` makes them: each SEQUENCE
  OF and SET OF that is in itself, and each other type that is in
  itself or from which one is entered, so that each loop in the types
  has one, and each type that has too many levels in it. Each type that
  is not one is never deeper than a number of levels below the last one
  that is, known before. If what is in a type that counts may then be
  too deep, it raises `TooDeep`, and the value is encoded or decoded
  again by the types compiled the second time.

- The second time, as `count_each()` makes them, each type counts how
  deep it is, and is an error if it is too deep, where the other
  runtimes have it.

A type that is in no loop and has 128 levels in it at most is never too
deep, and counts nothing.

A string that BER has in parts may be in parts nested in parts, and an
addition of a later version, which BER skips, may be nested in itself,
each as deep as the data has it. Those are levels too, below the level
of their type, as `beyond()` tells.

The recursion limit of Python is left as it is. What is too deep is
refused before it takes more frames of Python than a value as deep as
may be, which takes a few frames a level, and the default limit holds
them. A `RecursionError` is then of a limit lower than that, and not of
the data, and is raised as it is. Each call within a level runs in the
loop of the interpreter it is called from, which takes no room on the
stack of the thread, as the wrappers below tell.

"""

import inspect
import threading
import typing

# How many levels a value may be nested, below the type encoded or decoded.
MAX_DEPTH = 128

DATA_TOO_DEEP = "The data is nested too deeply."
VALUE_TOO_DEEP = "The value is nested too deeply."


class TooDeep(BaseException):
    """What a type compiled as it is first raises when what is in it may
    be too deep, for the value to be encoded or decoded again by the
    types compiled to count each level, which tell where. It is not an
    `Exception`, which the codecs catch.

    """


# The level of the value encoded or decoded in each thread that the last
# type that counts levels is at, in a list of one item: as deep as it is
# when each type counts, else as deep as it may be at most. A list in an
# attribute is read faster than a subclass of `threading.local`.
_LOCAL = threading.local()


def counter():
    """The list of the level of this thread."""

    try:
        return _LOCAL.cell
    except AttributeError:
        cell = _LOCAL.cell = [0]

        return cell


# The wrappers of the methods of the types that count levels. Each is
# made for the parameters of the method it wraps, with the same names
# and defaults, and calls the function of the method with the type it is
# bound to, by `_wrap()`. A call with `*args` and `**kwargs` would take
# longer, and a bound method called so would be run by Python in a loop
# of the interpreter of its own, which takes room on the stack of the
# thread at each level, where a function is run in the loop it is called
# from: a value as deep as may be would then overrun a small stack.

_LEVEL = """
def wrapper(PARAMETERS):
    cell = counter()
    depth = cell[0]

    if depth > MAX_DEPTH:
        raise error(POSITIONAL)

    cell[0] = depth + extra

    try:
        return function(node, ARGUMENTS)
    finally:
        cell[0] = depth
"""

_BUMP = """
def wrapper(PARAMETERS):
    cell = counter()
    depth = cell[0]
    cell[0] = depth + extra

    try:
        return function(node, ARGUMENTS)
    finally:
        cell[0] = depth
"""

_SKIP = """
def wrapper(PARAMETERS):
    cell = counter()
    depth = cell[0]

    if depth > MAX_DEPTH:
        return None

    cell[0] = depth + 1

    try:
        return function(node, ARGUMENTS)
    finally:
        cell[0] = depth
"""

# As `counter()`, without the call, as each value of a type that is in
# itself takes this.
_CUT = """
def wrapper(PARAMETERS):
    try:
        cell = _LOCAL.cell
    except AttributeError:
        cell = _LOCAL.cell = [0]

    depth = cell[0]

    if depth > deepest:
        raise TooDeep()

    cell[0] = depth + entry

    try:
        return function(node, ARGUMENTS)
    finally:
        cell[0] = depth
"""

# The names the wrappers use, which a method wrapped in one of them with
# a parameter of the same name is wrapped with `*args` and `**kwargs`.
_TAKEN = {
    "function",
    "node",
    "error",
    "extra",
    "deepest",
    "entry",
    "cell",
    "depth",
    "counter",
    "MAX_DEPTH",
    "TooDeep",
    "_LOCAL",
}

# What makes a wrapper, by its body and the parameters it takes.
_MAKERS: dict[tuple[str, str], typing.Callable[..., typing.Any]] = {}


def _wrap(body, method, **bound):
    """`body` made for the bound `method`, with the names of `bound`
    bound to their values.

    """

    function = method.__func__
    code = function.__code__
    names = code.co_varnames[1 : code.co_argcount]
    flags = code.co_flags & (inspect.CO_VARARGS | inspect.CO_VARKEYWORDS)

    if (
        flags
        or code.co_kwonlyargcount
        or code.co_posonlyargcount
        or _TAKEN & set(names)
    ):
        parameters = "*args, **kwargs"
        positional = "*args"
    else:
        parameters = positional = ", ".join(names)

    key = (body, parameters)
    maker = _MAKERS.get(key)

    if maker is None:
        source = body.replace("PARAMETERS", parameters)
        source = source.replace("POSITIONAL", positional)
        source = source.replace("ARGUMENTS", parameters)
        source = "def make(function, node, {}):\n{}\n    return wrapper\n".format(
            ", ".join(sorted(bound)),
            "\n".join("    " + line if line else line for line in source.splitlines()),
        )
        made: dict[str, typing.Any] = {}
        exec(
            compile(source, "<asnkitrt.codecs.depth wrapper>", "exec"), globals(), made
        )
        maker = _MAKERS[key] = made["make"]

    wrapper = maker(function, method.__self__, **bound)

    if parameters != "*args, **kwargs":
        wrapper.__defaults__ = function.__defaults__

    return wrapper


def level(method, error, extra=1):
    """`method` of a type at a level of its own, which is an `error` made
    from the arguments of the call if it is too deep, and is `extra`
    levels above what it calls.

    """

    return _wrap(_LEVEL, method, error=error, extra=extra)


def bump(method, extra=1):
    """`method` of what is a level of its own, but is not checked, as an
    item of XER that is a CHOICE, of which only the alternative is.

    """

    return _wrap(_BUMP, method, extra=extra)


def skip(method):
    """`method` of a type that only checks a value, and checks nothing of
    one that is too deep, which is then not encoded.

    """

    return _wrap(_SKIP, method)


def cut(method, entry, height):
    """`method` of a type that counts how deep it may be at most: `entry`
    levels below the last type that counts, at most, and with what is in
    it up to the next type that counts `height` levels below it, at most.
    If those may be too deep, it raises `TooDeep`.

    """

    return _wrap(_CUT, method, deepest=MAX_DEPTH - height - entry, entry=entry)


def unbumped(node, method, argument):
    """`method` of `argument`, called by `node` at the level it is called
    at, and not at the level `bump()` makes it. It is given one argument,
    and not `*args`, for what the wrappers above tell.

    """

    if not node.__dict__.get("depth_counted"):
        return method(argument)

    cell = counter()
    cell[0] -= 1

    try:
        return method(argument)
    finally:
        cell[0] += 1


def beyond(node, levels):
    """Whether what is `levels` levels below `node`, a type that is a level
    and that calls this from within one of its methods, is too deep. As
    it is first compiled, `node` knows how deep it may be at most, and
    this raises `TooDeep` if that is not enough to tell.

    """

    attributes = node.__dict__

    depth = counter()[0]

    if attributes.get("depth_counted"):
        return depth - 1 + levels > MAX_DEPTH

    if depth + attributes.get("depth_entry", 0) + levels <= MAX_DEPTH:
        return False

    raise TooDeep()


def again(compiled_type):
    """`compiled_type`, compiled for each of its types to count its level,
    to encode or decode a value again after `TooDeep`.

    """

    each = compiled_type.depth_again.compiled()

    return each[compiled_type.module_name][compiled_type.type_name]


class Again:
    """The types of a codec compiled to count each level, which `remake`
    compiles when they are first needed.

    """

    def __init__(self, remake):
        self._remake = remake
        self._compiled = None

    def compiled(self):
        if self._compiled is None:
            self._compiled = self._remake()

        return self._compiled


class Policy:
    """What a codec has of its types for `limit()` and `count_each()`."""

    def children(self, node) -> typing.Iterable[typing.Any]:
        """The types `node` calls."""

        raise NotImplementedError()

    def extra(self, node) -> int:
        """How many levels `node` is above the types it calls: 1, 2 for a
        SET OF with OBJECT of JER, and 0 for what is not a level.

        """

        from .compiler import Recursive

        return 0 if isinstance(node, Recursive) else 1

    def unchecked(self, node) -> int:
        """How many levels `node` may be above the types it calls on top of
        `extra()`, which are not checked, as an item of XER that is a
        CHOICE.

        """

        return 0

    def is_list(self, node) -> bool:
        """Whether `node` is a SEQUENCE OF or a SET OF, which counts once
        for all its items, and is the type of a loop to count in."""

        return getattr(node, "element_type", None) is not None

    def entries(self, node) -> typing.Iterable[str]:
        """The names of the methods by which `node` is called by the types
        it is in, to count in.

        """

        return [name for name in ("encode", "decode") if hasattr(node, name)]

    def sensitive(self, node) -> bool:
        """Whether `node` calls `beyond()`, as a string of BER."""

        return False

    def install(self, node, extra):
        """Wraps the methods of `node`, of which `extra` is that of
        `extra()`, in `level()` and the others, for each type to count
        its level.

        """

        raise NotImplementedError()


def _graph(compiled, policy):
    """The types of `compiled` by id, and the ids of the types each calls
    and of the types each is called by, and the types compiled."""

    roots = [
        compiled_type.type
        for types in compiled.values()
        for compiled_type in types.values()
    ]
    nodes: dict[int, typing.Any] = {}
    children: dict[int, list[int]] = {}
    stack = list(roots)

    while stack:
        node = stack.pop()

        if id(node) in nodes:
            continue

        nodes[id(node)] = node
        found = [child for child in policy.children(node) if child is not None]
        children[id(node)] = [id(child) for child in found]
        stack.extend(found)

    parents: dict[int, list[int]] = {key: [] for key in nodes}

    for key, found in children.items():
        for child in found:
            parents[child].append(key)

    return nodes, children, parents, [id(root) for root in roots]


def _loops(keys, children):
    """The types of `keys` that are in a loop of the types, within `keys`,
    by Tarjan's algorithm, without recursion.

    """

    index: dict[int, int] = {}
    low: dict[int, int] = {}
    on_stack: set[int] = set()
    stack: list[int] = []
    looped: set[int] = set()

    for start in keys:
        if start in index:
            continue

        work = [(start, iter(children[start]))]
        index[start] = low[start] = len(index)
        stack.append(start)
        on_stack.add(start)

        while work:
            key, it = work[-1]
            advanced = False

            for child in it:
                if child not in keys:
                    continue

                if child not in index:
                    index[child] = low[child] = len(index)
                    stack.append(child)
                    on_stack.add(child)
                    work.append((child, iter(children[child])))
                    advanced = True
                    break
                elif child in on_stack:
                    low[key] = min(low[key], index[child])

            if advanced:
                continue

            work.pop()

            if work:
                parent = work[-1][0]
                low[parent] = min(low[parent], low[key])

            if low[key] == index[key]:
                component = []

                while True:
                    member = stack.pop()
                    on_stack.discard(member)
                    component.append(member)

                    if member == key:
                        break

                if len(component) > 1 or key in children[key]:
                    looped.update(component)

    return looped


def _order(keys, children, stop):
    """`keys` with each before the types it calls, but those of `stop`,
    which may be in loops.

    """

    order = []
    seen: set[int] = set()

    for start in keys:
        if start in seen:
            continue

        seen.add(start)
        work = [(start, iter(children[start]))]

        while work:
            key, it = work[-1]

            for child in it:
                if child not in seen and child not in stop:
                    seen.add(child)
                    work.append((child, iter(children[child])))
                    break
            else:
                work.pop()
                order.append(key)

    order.reverse()

    return order


def limit(compiled, policy, remake):
    """Makes the types of `compiled`, the compiled types of a codec by
    module and by name, count how deep they may be at most where they
    may be too deep, and encode or decode again with the types `remake`
    compiles, to count each level, when they may be.

    """

    from .compiler import Recursive

    nodes, children, parents, roots = _graph(compiled, policy)
    extra = {
        key: policy.extra(node) + policy.unchecked(node) for key, node in nodes.items()
    }

    # The types that count: a SEQUENCE OF or a SET OF in each loop, else
    # what refers to a type it is in, and what enters a loop.
    looped = _loops(set(nodes), children)
    counting = {key for key in looped if policy.is_list(nodes[key])}
    rest = _loops(looped - counting, children)

    while rest:
        found = {key for key in rest if isinstance(nodes[key], Recursive)} or rest
        counting |= found
        rest = _loops(rest - found, children)

    for key in looped:
        counting.update(parent for parent in parents[key] if parent not in looped)

    def heights():
        # How many levels below each type there may be, up to the types
        # that count, which do it for what is below them.
        found: dict[int, int] = {}

        for key in reversed(_order(list(nodes), children, counting)):
            found[key] = max(
                (
                    extra[key] + found[child]
                    for child in children[key]
                    if child not in counting
                ),
                default=0,
            )

        return found

    height = heights()
    deep = {key for key in roots if key not in counting and height[key] > MAX_DEPTH}

    if deep:
        counting |= deep
        height = heights()

    # How many levels below the last type that counts each type may be.
    entry: dict[int, int] = {}

    for key in _order(list(nodes), children, counting):
        entry.setdefault(key, 0)
        below = (0 if key in counting else entry[key]) + extra[key]

        for child in children[key]:
            if entry.get(child, -1) < below:
                entry[child] = below

    for key in counting:
        node = nodes[key]

        for name in policy.entries(node):
            setattr(node, name, cut(getattr(node, name), entry[key], height[key]))

    for key, node in nodes.items():
        if policy.sensitive(node):
            node.depth_entry = 0 if key in counting else entry[key]

    holder = Again(remake)

    for types in compiled.values():
        for compiled_type in types.values():
            compiled_type.depth_again = holder


def count_each(compiled, policy):
    """Makes each of the types of `compiled`, the compiled types of a codec
    by module and by name, count its level, and be an error where it is
    too deep.

    """

    nodes, _, _, _ = _graph(compiled, policy)

    for node in nodes.values():
        extra = policy.extra(node)
        policy.install(node, extra)

        if extra:
            node.depth_counted = True
