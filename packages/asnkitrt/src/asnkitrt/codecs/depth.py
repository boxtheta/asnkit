# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: MIT

"""How deep a value may be nested, as the runtimes for Rust and the JVM
have it: 128 levels below the type that is encoded or decoded, each
SEQUENCE, SET, CHOICE, SEQUENCE OF and SET OF, and what is in them, a
level, but a reference to a type, which is the type it refers to.
What is deeper is an error, of the data when it is decoded and of the
value when it is encoded, and is never a `RecursionError`.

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

"""

import sys
import threading
import typing

# How many levels a value may be nested, below the type encoded or decoded.
MAX_DEPTH = 128

# How many frames of Python a level may take, at most, as an explicit tag
# of BER takes more than the others, and the frames there may be before.
FRAMES_PER_LEVEL = 16
FRAMES_BEFORE = 1000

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


def _cell():
    """The list of the level of this thread."""

    try:
        return _LOCAL.cell
    except AttributeError:
        cell = _LOCAL.cell = [0]

        return cell


def level(method, error, extra=1):
    """`method` of a type at a level of its own, which is an `error` made
    from the arguments of the call if it is too deep, and is `extra`
    levels above what it calls.

    """

    def counted(*args, **kwargs):
        cell = _cell()
        depth = cell[0]

        if depth > MAX_DEPTH:
            raise error(*args)

        cell[0] = depth + extra

        try:
            return method(*args, **kwargs)
        finally:
            cell[0] = depth

    return counted


def check(method, error):
    """`method` of what is at the level of the type it calls, which is an
    `error` if that is too deep, as an explicit tag of BER, of which the
    tag is where the value is.

    """

    def checked(*args, **kwargs):
        if _cell()[0] > MAX_DEPTH:
            raise error(*args)

        return method(*args, **kwargs)

    return checked


def bump(method, extra=1):
    """`method` of what is a level of its own, but is not checked, as an
    item of XER that is a CHOICE, of which only the alternative is.

    """

    def bumped(*args, **kwargs):
        cell = _cell()
        depth = cell[0]
        cell[0] = depth + extra

        try:
            return method(*args, **kwargs)
        finally:
            cell[0] = depth

    return bumped


def skip(method):
    """`method` of a type that only checks a value, and checks nothing of
    one that is too deep, which is then not encoded.

    """

    def skipping(*args, **kwargs):
        cell = _cell()
        depth = cell[0]

        if depth > MAX_DEPTH:
            return None

        cell[0] = depth + 1

        try:
            return method(*args, **kwargs)
        finally:
            cell[0] = depth

    return skipping


def cut(method, entry, height):
    """`method` of a type that counts how deep it may be at most: `entry`
    levels below the last type that counts, at most, and with what is in
    it up to the next type that counts `height` levels below it, at most.
    If those may be too deep, it raises `TooDeep`.

    """

    deepest = MAX_DEPTH - height - entry

    def counted(*args, **kwargs):
        # As `_cell()`, without the call, as each value of the type that
        # is in itself takes this.
        try:
            cell = _LOCAL.cell
        except AttributeError:
            cell = _LOCAL.cell = [0]

        depth = cell[0]

        if depth > deepest:
            raise TooDeep()

        cell[0] = depth + entry

        try:
            return method(*args, **kwargs)
        finally:
            cell[0] = depth

    return counted


def unbumped(node, method, *args):
    """`method` of `args`, called by `node` at the level it is called at,
    and not at the level `bump()` makes it.

    """

    if not node.__dict__.get("depth_counted"):
        return method(*args)

    cell = _cell()
    cell[0] -= 1

    try:
        return method(*args)
    finally:
        cell[0] += 1


def beyond(node, levels):
    """Whether what is `levels` levels below `node`, a type that is a level
    and that calls this from within one of its methods, is too deep. As
    it is first compiled, `node` knows how deep it may be at most, and
    this raises `TooDeep` if that is not enough to tell.

    """

    attributes = node.__dict__

    depth = _cell()[0]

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


# Room for as many levels as may be taken, so that a value too deep is
# one, and not a `RecursionError` before.
_ROOM = (MAX_DEPTH + 2) * FRAMES_PER_LEVEL + FRAMES_BEFORE


def _room():
    if sys.getrecursionlimit() < _ROOM:
        sys.setrecursionlimit(_ROOM)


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

    if counting or max(height.values(), default=0) > MAX_DEPTH // 4:
        _room()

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
    _room()

    for node in nodes.values():
        extra = policy.extra(node)
        policy.install(node, extra)

        if extra:
            node.depth_counted = True
