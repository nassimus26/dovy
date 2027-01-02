# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# What `dovy dap` teaches lldb about Dovy's values (chapter 20.2): text as
# text, a collection as its elements whatever it is made of, an enum as its
# variant with its fields, `T?` as its value or `null`, an object as its
# fields. It also evaluates Dovy expressions over the variables of a frame,
# for the watches, the hovers and the conditions of breakpoints.
#
# A list is the address of its block, whose debug type points to the type
# of an element. Every other collection is made of lists, so their layout
# is that of the fields in `src/std/collections` and the prelude's `Map`
# and `Set`; a test keeps the two together.

import json
import os
import re

import lldb

LIST_LEN = 16
LIST_ELEMS = 32
# The children shown at once, and how much of them a line of text shows.
SHOWN = 1000
FEW = 6
WIDE = 120


# ---------------------------------------------------------------- reading


def raw(v):
    """`v` with its fields in memory, not as shown."""
    return v.GetNonSyntheticValue()


def type_name(v):
    return v.GetType().GetName() or ""


def target(v):
    """The fields of `v`, through its pointer when it is an object."""
    v = raw(v)
    return raw(v.Dereference()) if v.TypeIsPointerType() else v


def field(v, name):
    m = target(v).GetChildMemberWithName(name)
    return raw(m) if m.IsValid() else None


def number(v):
    return v.GetValueAsSigned()


def is_list(v):
    return v is not None and type_name(v).startswith("List<") and raw(v).GetNumChildren() == 1


def named(v, name):
    return v.CreateValueFromAddress(name, v.GetLoadAddress(), v.GetType())


def size_of(block, process):
    """The length of the list at `block`, or None where there is none."""
    if block == 0:
        return 0
    error = lldb.SBError()
    n = process.ReadUnsignedFromMemory(block + LIST_LEN, 8, error)
    return n if error.Success() and n < 1 << 40 else None


class Items:
    """The elements of a list, read when they are asked for."""

    def __init__(self, v):
        self.list = raw(v)
        block = self.list.GetChildAtIndex(0)
        self.start = block.GetValueAsUnsigned()
        self.type = block.GetType().GetPointeeType()
        self.size = self.type.GetByteSize()
        self.count = size_of(self.start, v.GetProcess()) or 0

    def at(self, i, name=None):
        if not 0 <= i < self.count:
            return None
        addr = self.start + LIST_ELEMS + i * self.size
        return raw(self.list.CreateValueFromAddress(name or "[%d]" % i, addr, self.type))

    def __iter__(self):
        for i in range(self.count):
            yield self.at(i)


def whole(v, value, type="Int"):
    """An `Int` that no memory holds."""
    t = v.GetTarget().FindFirstType(type)
    data = lldb.SBData.CreateDataFromSInt64Array(v.GetProcess().GetByteOrder(), v.GetProcess().GetAddressByteSize(), [value])
    return v.CreateValueFromData("value", data, t)


def some(v):
    """The value of a `T?`, or None for null."""
    if not type_name(v).endswith("?"):
        return raw(v)
    flag = field(v, "some")
    if flag is None or not flag.GetValueAsUnsigned():
        return None
    return field(v, "value")


def variant(v):
    """An enum's variant and its fields in place, or None for another type."""
    v = raw(v)
    if v.TypeIsPointerType() or v.GetNumChildren() != 1:
        return None
    tag = raw(v.GetChildAtIndex(0))
    if tag.GetName() != "variant" or not type_name(tag).endswith(".tag"):
        return None
    name = tag.GetValue() or "?"
    t = v.GetTarget().FindFirstType("%s.%s" % (type_name(v), name))
    if not t.IsValid():
        return name, []
    held = raw(v.CreateValueFromAddress(name, v.GetLoadAddress(), t))
    return name, [raw(held.GetChildAtIndex(i)) for i in range(held.GetNumChildren())]


# ------------------------------------------------------------ collections
#
# Each reads a collection's fields and gives how many elements it has and
# an iterator over them: a value for a sequence, a (key, value) for a map.


def pair(v):
    t = target(v)
    return raw(t.GetChildAtIndex(0)), raw(t.GetChildAtIndex(1))


def bits_of(words):
    for w, word in enumerate(Items(words)):
        bits = word.GetValueAsUnsigned()
        while bits:
            low = bits & -bits
            yield w * 64 + low.bit_length() - 1
            bits ^= low


def map_pairs(v):
    gone = set(bits_of(field(v, "gone")))
    for i, e in enumerate(Items(field(v, "pairs"))):
        if i not in gone:
            yield pair(e)


def read_map(v):
    return number(field(v, "live")), map_pairs(v)


def read_set(v):
    n, pairs = read_map(field(v, "map"))
    return n, (k for k, _ in pairs)


def read_list(v):
    items = Items(v)
    return items.count, iter(items)


def read_deque(v):
    front, back = Items(field(v, "front")), Items(field(v, "back"))

    def each():
        # The front half is kept from its last element to its first.
        for i in reversed(range(front.count)):
            yield front.at(i)
        yield from back

    return front.count + back.count, each()


def read_linked(v):
    items, nexts = Items(field(v, "items")), Items(field(v, "nexts"))

    def each():
        at = number(field(v, "head"))
        for _ in range(items.count):
            if at < 0:
                return
            yield some(items.at(at))
            at = number(nexts.at(at))

    return number(field(v, "size")), each()


def read_heap(v):
    return read_list(field(v, "heap"))


def compare(a, b):
    a, b = scalar(a), scalar(b)
    return (a > b) - (a < b)


def read_sorted(v):
    """A `SortedMap`, and the views `range`, `headMap` and `descending`."""
    tree = field(v, "tree")
    ks, vs = Items(field(tree, "ks")), Items(field(tree, "vs"))
    low, high = some(field(v, "low")), some(field(v, "high"))
    order = field(v, "order")
    own = order is not None and type_name(order).endswith("?") and some(order) is not None
    if own and (low or high):
        raise ValueError("a view whose order only the program knows")

    def inside(k):
        if low:
            c = compare(k, field(low, "key"))
            if c < 0 or c == 0 and not field(low, "inclusive").GetValueAsUnsigned():
                return False
        if high:
            c = compare(k, field(high, "key"))
            if c > 0 or c == 0 and not field(high, "inclusive").GetValueAsUnsigned():
                return False
        return True

    back = field(v, "reversed").GetValueAsUnsigned()

    def each():
        for c in reversed(range(ks.count)) if back else range(ks.count):
            kept, values = Items(ks.at(c)), Items(vs.at(c))
            for i in reversed(range(kept.count)) if back else range(kept.count):
                if inside(kept.at(i)):
                    yield kept.at(i), values.at(i)

    return sum(1 for _ in each()) if low or high else number(field(tree, "size")), each()


def read_tree(v):
    ks, vs = Items(field(v, "ks")), Items(field(v, "vs"))
    return number(field(v, "size")), (p for c in range(ks.count) for p in zip(Items(ks.at(c)), Items(vs.at(c))))


def keys_of(read, name):
    def keys(v):
        n, pairs = read(field(v, name))
        return n, (k for k, _ in pairs)

    return keys


def inner(read, name):
    return lambda v: read(field(v, name))


def read_multi(v):
    lists = Items(field(v, "lists"))
    n, pairs = read_map(field(v, "index"))
    return n, ((k, lists.at(number(i))) for k, i in pairs)


def read_table(v):
    rows = Items(field(v, "rowMaps"))
    n, pairs = read_map(field(v, "rowIndex"))
    return n, ((k, rows.at(number(i))) for k, i in pairs)


def read_bits(v):
    words = field(v, "words")
    return sum(1 for _ in bits_of(words)), (whole(v, i) for i in bits_of(words))


def read_enum_map(v):
    ks, vs = Items(field(v, "ks")), Items(field(v, "vs"))
    return ks.count, ((ks.at(number(s)), vs.at(number(s))) for s in Items(field(v, "slots")) if number(s) >= 0)


def read_enum_set(v):
    words, variants = field(v, "words"), Items(field(v, "variants"))
    return sum(1 for _ in bits_of(words)), (some(variants.at(i)) for i in bits_of(words))


def read_identity(v):
    n, pairs = read_map(field(v, "map"))
    return n, (pair(e) for _, e in pairs)


def read_weak(v):
    def each():
        for _, e in map_pairs(field(v, "map")):
            key = field(e, "key")
            if key is not None and key.GetValueAsUnsigned():
                yield key, field(e, "value")

    return sum(1 for _ in each()), each()


def read_recency(v):
    ks, vs, nexts = Items(field(v, "ks")), Items(field(v, "vs")), Items(field(v, "next"))

    def each():
        at = number(field(v, "oldest"))
        for _ in range(ks.count):
            if at < 0:
                return
            yield ks.at(at), vs.at(at)
            at = number(nexts.at(at))

    return ks.count, each()


def read_pool(v):
    def each():
        for slot in Items(field(v, "slots")):
            item = some(field(slot, "item"))
            if item is not None and not (item.TypeIsPointerType() and item.GetValueAsUnsigned() == 0):
                yield item

    return sum(1 for _ in each()), each()


def read_small(v):
    n, spill, held = number(field(v, "size")), field(v, "spill"), field(v, "inline")
    if Items(spill).count:
        return read_list(spill)
    return n, (some(raw(held.GetChildAtIndex(i))) for i in range(n))


def read_persistent(v):
    def under(node):
        if node is None or node.GetValueAsUnsigned() == 0:
            return
        yield from Items(field(node, "items"))
        for kid in Items(field(node, "kids")):
            yield from under(kid)

    def each():
        yield from under(field(v, "root"))
        yield from Items(field(v, "tail"))

    return number(field(v, "size")), each()


def read_hash_trie(v):
    def under(node):
        for e in Items(field(node, "entries")):
            yield pair(e)
        for kid in Items(field(node, "kids")):
            yield from under(kid)

    return number(field(v, "size")), under(field(v, "root"))


def read_trie(v):
    label, kids, at, vals = (Items(field(v, f)) for f in ("label", "kids", "valueAt", "vals"))
    prefix = string(field(v, "prefix"))

    def under(node, path):
        place = number(at.at(node))
        if place >= 0 and path.startswith(prefix):
            yield quoted(path), vals.at(place)
        for kid in Items(kids.at(node)):
            i = number(kid)
            step = path + string(label.at(i))
            if step.startswith(prefix) or prefix.startswith(step):
                yield from under(i, step)

    return (vals.count if not prefix else sum(1 for _ in under(0, ""))), under(0, "")


def read_ranges(v):
    n, pairs = read_sorted(field(v, "map"))
    return n, (("%s..<%s" % (text(a), text(b)), b) for a, b in pairs)


def read_range_map(v):
    n, pairs = read_sorted(field(v, "map"))
    return n, (("%s..<%s" % (text(a), text(pair(e)[0])), pair(e)[1]) for a, e in pairs)


# A collection by its name: the field that tells it from a program's own
# type of that name, how it is read, and whether it has keys.
KINDS = {
    "List": ("block", read_list, False),
    "Map": ("pairs", read_map, True),
    "Set": ("map", read_set, False),
    "Deque": ("front", read_deque, False),
    "LinkedList": ("nexts", read_linked, False),
    "PriorityQueue": ("heap", read_heap, False),
    "SortedTree": ("sums", read_tree, True),
    "SortedMap": ("tree", read_sorted, True),
    "SortedSet": ("map", keys_of(read_sorted, "map"), False),
    "SortedMultiSet": ("counts", inner(read_sorted, "counts"), True),
    "SortedMultiMap": ("map", inner(read_sorted, "map"), True),
    "MultiMap": ("lists", read_multi, True),
    "MultiSet": ("counts", inner(read_map, "counts"), True),
    "BiMap": ("backward", inner(read_map, "forward"), True),
    "Table": ("rowMaps", read_table, True),
    "BitSet": ("words", read_bits, False),
    "EnumMap": ("slots", read_enum_map, True),
    "EnumSet": ("variants", read_enum_set, False),
    "IdentityMap": ("map", read_identity, True),
    "IdentitySet": ("map", keys_of(read_identity, "map"), False),
    "WeakMap": ("puts", read_weak, True),
    "RecencyMap": ("oldest", read_recency, True),
    "Pool": ("slots", read_pool, False),
    "SmallList": ("spill", read_small, False),
    "PersistentList": ("tail", read_persistent, False),
    "PersistentMap": ("root", read_hash_trie, True),
    "PersistentSet": ("map", keys_of(read_hash_trie, "map"), False),
    "Trie": ("valueAt", read_trie, True),
    "RangeSet": ("map", read_ranges, True),
    "RangeMap": ("map", read_range_map, True),
}


def collection(v):
    """How many elements `v` has, an iterator over them, and whether they
    have keys; None when `v` is no collection."""
    name = type_name(v)
    kind = KINDS.get(name.split("<")[0])
    if kind is None or name.endswith("?") or v.TypeIsPointerType() or field(v, kind[0]) is None:
        return None
    try:
        n, items = kind[1](v)
    except (ValueError, TypeError, AttributeError):
        return None
    return n, items, kind[2]


# ------------------------------------------------------------------- text


def string(v):
    """A `String`'s text: UTF-8 bytes and a length, not ended by a zero;
    one of up to 7 bytes may lie in the pointer's own word, whose lowest
    bit is then set."""
    p, n = field(v, "ptr").GetValueAsUnsigned(), field(v, "len").GetValueAsUnsigned()
    if not n:
        return ""
    if p & 1:
        return p.to_bytes(8, "little")[1:n + 1].decode("utf-8", "replace")
    data = v.GetProcess().ReadMemory(p, min(n, 1 << 20), lldb.SBError())
    return (data or b"").decode("utf-8", "replace")


def quoted(s):
    return '"%s"' % s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")


def bare(name):
    """A type's name without its parameters: `Node` of `Node<Int> *`."""
    return re.sub(r"[<\s].*", "", name)


def text(v, depth=0):
    """`v` in one line, as Dovy would write it."""
    if v is None:
        return "null"
    if isinstance(v, str):
        return v
    v = raw(v)
    name = type_name(v)
    if name == "String":
        return quoted(string(v))
    if name == "Char":
        return "'%s'" % chr(min(v.GetValueAsUnsigned(), 0x10FFFF))
    if name.endswith("?") and not v.TypeIsPointerType():
        return text(some(v), depth)
    found = collection(v)
    if found:
        return elements(found, depth)
    case = variant(v)
    if case:
        return case[0] + (fields(case[1], depth) if case[1] else "")
    if v.TypeIsPointerType():
        if not v.GetValueAsUnsigned():
            return "null"
        if v.GetType().GetPointeeType().GetTypeClass() != lldb.eTypeClassStruct:
            return v.GetValue() or ""
        return bare(name) + fields(None if depth > 1 else members(v), depth)
    if v.GetType().GetCanonicalType().GetTypeClass() == lldb.eTypeClassStruct:
        return ("" if name.startswith("(") else bare(name)) + fields(None if depth > 1 else members(v), depth, name.startswith("("))
    return plain(v)


def plain(v):
    """A number in as few digits as say which it is, `true`, `false`."""
    n = scalar(v)
    return repr(n) if isinstance(n, float) else v.GetValue() or ""


def members(v):
    """The fields of `v`; those of a tuple by their places, as in `pair.0`."""
    t = target(v)
    of = [raw(t.GetChildAtIndex(i)) for i in range(t.GetNumChildren())]
    return [named(f, str(i)) for i, f in enumerate(of)] if type_name(t).startswith("(") else of


def fields(of, depth, tuple=False):
    if of is None:
        return "(...)"
    shown = [(text(f, depth + 1) if tuple or f.GetName().startswith("[") else "%s = %s" % (f.GetName(), text(f, depth + 1))) for f in of[:FEW]]
    return "(" + ", ".join(shown + ["..."] * (len(of) > FEW)) + ")"


def elements(found, depth):
    n, items, keyed = found
    if depth > 2:
        return "[...]" if n else "[]"
    out, wide = [], 0
    for e in items:
        if len(out) == FEW or wide > WIDE:
            out.append("...")
            break
        out.append("%s: %s" % (text(e[0], depth + 1), text(e[1], depth + 1)) if keyed else text(e, depth + 1))
        wide += len(out[-1])
    return "[" + ", ".join(out) + "]" if out or not keyed else "[:]"


def summary(v, _):
    try:
        found = collection(v)
        if found:
            n = found[0]
            return "%d element%s%s" % (n, "" if n == 1 else "s", " " + elements(found, 0) if n else "")
        return text(v)
    except Exception as e:  # What lldb shows is then the value itself.
        return "(%s)" % e


# --------------------------------------------------------------- children


class Children:
    """What a value opens to: a collection's elements, a variant's fields,
    the value of a `T?`, or its own fields."""

    def __init__(self, v, _):
        self.v = v
        self.update()

    def update(self):
        self.list, self.made, self.index, self.extra = None, [], {}, None
        try:
            self.read()
        except Exception:
            self.list, self.made = None, members(self.v)
        return False

    def read(self):
        v = raw(self.v)
        while v is not None and type_name(v).endswith("?") and not v.TypeIsPointerType():
            v = some(v)
        if v is None or type_name(v) == "String":
            return
        if is_list(v):
            self.list = Items(v)
            return
        found = collection(v)
        if found:
            _, items, keyed = found
            for i, e in enumerate(items):
                if i == SHOWN:
                    break
                name = "[%s]" % text(e[0]) if keyed else "[%d]" % i
                e = e[1] if keyed else e
                self.made.append(self.renamed(e, name))
            return
        case = variant(v)
        if case:
            self.made = case[1]
        elif v.TypeIsPointerType() or v.GetType().GetCanonicalType().GetTypeClass() == lldb.eTypeClassStruct:
            self.made = members(v)

    def renamed(self, e, name):
        if e.GetLoadAddress() != lldb.LLDB_INVALID_ADDRESS:
            return named(e, name)
        return e.CreateValueFromData(name, e.GetData(), e.GetType())

    def num_children(self, most=SHOWN):
        return min(self.list.count, SHOWN) if self.list else len(self.made)

    def has_children(self):
        return self.num_children() > 0

    def get_child_index(self, name):
        if self.list:
            m = re.match(r"^\[(\d+)\]$", name)
            return int(m.group(1)) if m else -1
        return next((i for i, e in enumerate(self.made) if e.GetName() == name), -1)

    def get_child_at_index(self, i):
        if self.list:
            return self.list.at(i)
        return self.made[i] if 0 <= i < len(self.made) else None


SCALARS = re.compile(r"^(Int|Bool|Float|Char|String|[iuf]\d+)$")


def ours(t):
    """Whether `t` is a type of a Dovy program that opens to something else
    than its fields in memory."""
    if t.IsPointerType():
        return False
    name = t.GetName() or ""
    if name.endswith("?") or name.startswith("(") or name == "String" or name.split("<")[0] in KINDS:
        return True
    return t.GetNumberOfFields() == 1 and (t.GetFieldAtIndex(0).GetType().GetName() or "").endswith(".tag")


def opens(t, _):
    return ours(t)


def told(t, _):
    """Whether `summary` writes a value of type `t`."""
    if t.IsPointerType():
        p = t.GetPointeeType()
        return p.GetTypeClass() == lldb.eTypeClassStruct and not SCALARS.match(p.GetName() or "") and p.GetNumberOfFields() > 0
    return t.GetName() in ("Char", "Float", "f64", "f32") or ours(t) or t.GetCanonicalType().GetTypeClass() == lldb.eTypeClassStruct


# ------------------------------------------------------------ expressions


class Problem(Exception):
    pass


class Case:
    """`Discount.None` in an expression: a variant by its name."""

    def __init__(self, name):
        self.name = name


TOKEN = re.compile(r"""\s*(?:(\d[\d_]*\.\d[\d_]*(?:[eE][+-]?\d+)?|0x[0-9a-fA-F_]+|0b[01_]+|\d[\d_]*)|([^\W\d]\w*)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(===|!==|==|!=|<=|>=|<<|>>|\?\?|\?\.|&&|\|\||[-+*/%<>()\[\].,!&|^~]))""")
LEVELS = [["??"], ["or", "||"], ["and", "&&"], ["==", "!=", "===", "!==", "<", "<=", ">", ">=", "in"], ["|"], ["^"], ["&"], ["<<", ">>"], ["+", "-"], ["*", "/", "%"]]


def scalar(v):
    """`v` as a Python value when it is a number, a text or a truth value."""
    if not isinstance(v, lldb.SBValue):
        return v
    v = raw(v)
    name = type_name(v)
    if name == "String":
        return string(v)
    if name == "Char":
        return chr(min(v.GetValueAsUnsigned(), 0x10FFFF))
    if name == "Bool":
        return v.GetValueAsUnsigned() != 0
    if name in ("Float", "f64", "f32"):
        return v.GetData().GetDouble(lldb.SBError(), 0) if v.GetByteSize() == 8 else v.GetData().GetFloat(lldb.SBError(), 0)
    if re.match(r"^u\d+$", name):
        return v.GetValueAsUnsigned()
    if re.match(r"^(Int|i\d+)$", name):
        return v.GetValueAsSigned()
    if name.endswith("?") and not v.TypeIsPointerType():
        inside = some(v)
        return None if inside is None else scalar(inside)
    if v.TypeIsPointerType() and v.GetValueAsUnsigned() == 0:
        return None
    case = variant(v)
    return Case(case[0]) if case and not case[1] else v


class Evaluator:
    def __init__(self, frame, source):
        self.frame, self.tokens, self.at = frame, [], 0
        end, source = 0, source.strip()
        while end < len(source):
            m = TOKEN.match(source, end)
            if not m:
                raise Problem("cannot read `%s`" % source[end:])
            self.tokens.append((m.lastindex, m.group(m.lastindex)))
            end = m.end()

    def peek(self):
        return self.tokens[self.at][1] if self.at < len(self.tokens) else None

    def take(self, word=None):
        if self.at == len(self.tokens) or word not in (None, self.peek()):
            raise Problem("expected %s" % ("`%s`" % word if word else "an expression"))
        self.at += 1
        return self.tokens[self.at - 1]

    def value(self):
        v = self.binary(0)
        if self.at < len(self.tokens):
            raise Problem("`%s` was not expected here" % self.peek())
        return v

    def binary(self, level):
        if level == len(LEVELS):
            return self.unary()
        if level == 3 and self.peek() == "not":
            self.take()
            return not self.truth(self.binary(level))
        left = self.binary(level + 1)
        while self.peek() in LEVELS[level]:
            left = self.apply(self.take()[1], left, lambda: self.binary(level + 1))
        return left

    def truth(self, v):
        v = scalar(v)
        if not isinstance(v, bool):
            raise Problem("a condition is a `Bool`")
        return v

    def skipped(self, right):
        """The right side that is not needed: read, its failure ignored."""
        try:
            right()
        except Problem:
            depth = 0
            while self.at < len(self.tokens) and (depth or self.peek() not in (")", "]", "or", "||", ",")):
                depth += {"(": 1, "[": 1, ")": -1, "]": -1}.get(self.take()[1], 0)

    def apply(self, op, left, right):
        if op in ("and", "&&", "or", "||"):
            early = self.truth(left) == (op in ("or", "||"))
            if early:
                self.skipped(right)
                return op in ("or", "||")
            return self.truth(right())
        if op == "??":
            if scalar(left) is None:
                return right()
            self.skipped(right)
            return left
        b = right()
        if op == "in":
            found = collection(b) if isinstance(b, lldb.SBValue) else None
            if not found:
                raise Problem("`in` looks in a collection")
            return any(self.same(left, e[0] if found[2] else e) for e in found[1])
        if op in ("==", "===", "!=", "!=="):
            return self.same(left, b) == (op[0] == "=")
        a, b = scalar(left), scalar(b)
        known = (int, float, str)
        if not isinstance(a, known) or not isinstance(b, known) or isinstance(a, str) != isinstance(b, str):
            raise Problem("`%s` takes two numbers or two texts" % op)
        if op in ("<", "<=", ">", ">="):
            return {"<": a < b, "<=": a <= b, ">": a > b, ">=": a >= b}[op]
        if op == "+":
            return a + b
        if isinstance(a, str):
            raise Problem("`%s` takes two numbers" % op)
        if op in ("/", "%"):
            if isinstance(a, int) and isinstance(b, int):
                if b == 0:
                    raise Problem("division by zero")
                q = abs(a) // abs(b) * (1 if (a < 0) == (b < 0) else -1)
                return q if op == "/" else a - q * b
            if b == 0:
                return float("nan") if op == "%" or a == 0 else float("inf") * (1 if a > 0 else -1)
            import math

            return a / b if op == "/" else math.fmod(a, b)
        try:
            return {"-": lambda: a - b, "*": lambda: a * b, "|": lambda: a | b, "&": lambda: a & b, "^": lambda: a ^ b, "<<": lambda: a << b, ">>": lambda: a >> b}[op]()
        except (TypeError, ValueError):
            raise Problem("`%s` takes two integers" % op)

    def same(self, a, b):
        a, b = scalar(a), scalar(b)
        if isinstance(a, Case) or isinstance(b, Case):
            names = [x.name if isinstance(x, Case) else (variant(x) or [None])[0] if isinstance(x, lldb.SBValue) else None for x in (a, b)]
            return names[0] == names[1]
        if isinstance(a, lldb.SBValue) and isinstance(b, lldb.SBValue):
            if a.TypeIsPointerType() and b.TypeIsPointerType() and a.GetValueAsUnsigned() == b.GetValueAsUnsigned():
                return True
            return type_name(a) == type_name(b) and deep(a) == deep(b)
        if isinstance(a, lldb.SBValue) or isinstance(b, lldb.SBValue):
            return False
        return a == b

    def unary(self):
        op = self.peek()
        if op in ("-", "+", "!", "not", "~"):
            self.take()
            v = self.unary()
            if op in ("!", "not"):
                return not self.truth(v)
            v = scalar(v)
            if isinstance(v, bool) or not isinstance(v, (int, float)) or op == "~" and not isinstance(v, int):
                raise Problem("`%s` takes a number" % op)
            return {"-": lambda: -v, "+": lambda: v, "~": lambda: ~v}[op]()
        v = self.primary()
        while self.peek() in (".", "?.", "[", "!"):
            op = self.take()[1]
            if op == "!":
                continue
            if op == "[":
                v = self.element(v, self.key())
                continue
            if op == "?." and scalar(v) is None:
                v = None
                self.take()
                continue
            kind, name = self.take()
            if kind not in (1, 2):
                raise Problem("expected the name of a member")
            # `pair.0.1` reads as the number 0.1.
            for part in name.split(".") if kind == 1 else [name]:
                v = self.member(v, part)
            if self.peek() == "(":
                raise Problem("`%s()` is a call: the debugger reads values and does not run the program's functions" % name)
        return v

    def key(self):
        """What stands in `[ ]`; a variant may lack its enum's name there,
        as in the names of an `EnumMap`'s elements."""
        kind, word = self.tokens[self.at] if self.at < len(self.tokens) else (0, "")
        after = self.tokens[self.at + 1][1] if self.at + 1 < len(self.tokens) else None
        if kind == 2 and after == "]" and word[0].isupper() and self.variable(word) is None:
            key = Case(self.take()[1])
        else:
            key = self.binary(0)
        self.take("]")
        return key

    def element(self, v, key):
        found = collection(v) if isinstance(v, lldb.SBValue) else None
        if found and is_list(v):
            i = scalar(key)
            items = Items(v)
            if isinstance(i, bool) or not isinstance(i, int):
                raise Problem("a list is read by an `Int`")
            if not 0 <= i < items.count:
                raise Problem("index %d of %d element%s" % (i, items.count, "" if items.count == 1 else "s"))
            return items.at(i)
        if found and found[2]:
            return next((e for k, e in found[1] if (k == text_of(key)[1] if isinstance(k, str) else self.same(k, key))), None)
        if found:
            for i, e in enumerate(found[1]):
                if i == scalar(key):
                    return e
            raise Problem("no element %s" % text_of(key)[1])
        s = scalar(v)
        if isinstance(v, lldb.SBValue) and field(v, "[%s]" % scalar(key)) is not None:
            return field(v, "[%s]" % scalar(key))
        raise Problem("a value of type `%s` has no elements" % (shown_type(v) if not isinstance(s, str) else "String"))

    def member(self, v, name):
        if isinstance(v, lldb.SBValue):
            v = some(v) if type_name(v).endswith("?") and not v.TypeIsPointerType() else raw(v)
            if v is not None and v.TypeIsPointerType() and not v.GetValueAsUnsigned():
                v = None
        if v is None:
            raise Problem("`null` has no member `%s`" % name)
        s = scalar(v)
        if isinstance(s, str):
            if name in ("isEmpty", "byteCount"):
                n = len(s.encode("utf-8"))
                return n == 0 if name == "isEmpty" else n
        found = collection(v) if isinstance(v, lldb.SBValue) else None
        if found:
            if name in ("count", "isEmpty"):
                return found[0] if name == "count" else found[0] == 0
            if name in ("first", "last") and not found[2]:
                e = None
                for e in found[1]:
                    if name == "first":
                        break
                return e
        if isinstance(v, lldb.SBValue):
            case = variant(v)
            m = next((f for f in (case[1] if case else members(v)) if f.GetName() == name), None)
            if m is not None:
                return m
        raise Problem("a value of type `%s` has no field `%s` that the debugger can read" % (shown_type(v), name))

    def primary(self):
        kind, word = self.take()
        if kind == 1:
            plain = word.replace("_", "")
            return float(plain) if "." in plain and not plain.startswith("0x") else int(plain, 0) if plain[:2] in ("0x", "0b") else int(plain)
        if kind == 3:
            return re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t", "0": "\0"}.get(m.group(1), m.group(1)), word[1:-1])
        if word == "(":
            v = self.binary(0)
            self.take(")")
            return v
        if kind != 2:
            raise Problem("`%s` was not expected here" % word)
        if word in ("true", "false", "null"):
            return {"true": True, "false": False, "null": None}[word]
        v = self.variable(word)
        if v is not None:
            return v
        if self.peek() == "(" and re.match(r"^(Int|Float|[iuf]\d+)$", word):
            self.take()
            n = scalar(self.binary(0))
            self.take(")")
            if isinstance(n, bool) or not isinstance(n, (int, float)):
                raise Problem("`%s` takes a number" % word)
            return float(n) if word[0] in "fF" else int(n)
        if self.peek() == "." and word[0].isupper():
            self.take()
            return Case(self.take()[1])
        if self.peek() == "(":
            raise Problem("`%s()` is a call: the debugger reads values and does not run the program's functions" % word)
        raise Problem("no variable `%s` here" % word)

    def variable(self, name):
        v = self.frame.FindVariable(name)
        if v.IsValid() and v.GetError().Success():
            return raw(v)
        own = self.frame.FindVariable("self")
        return field(raw(own), name) if own.IsValid() else None


def deep(v):
    """`v` written whole, to compare two values."""
    found = collection(v)
    if found:
        each = ["%s:%s" % (deep_or(k), deep_or(e)) for k, e in found[1]] if found[2] else [deep_or(e) for e in found[1]]
        return "[" + ",".join(each) + "]"
    s = scalar(v)
    if not isinstance(s, lldb.SBValue):
        return "%s" % (s.name if isinstance(s, Case) else repr(s))
    if s.TypeIsPointerType():
        return s.GetValue()
    case = variant(s)
    return "%s(%s)" % (case[0] if case else "", ",".join(deep(f) for f in (case[1] if case else members(s))))


def deep_or(v):
    return v if isinstance(v, str) else "null" if v is None else deep(v)


def shown_type(v):
    if isinstance(v, lldb.SBValue):
        return type_name(v).replace(" *", "")
    if isinstance(v, Case):
        return "enum"
    return {bool: "Bool", int: "Int", float: "Float", str: "String"}.get(type(v), "Null")


def text_of(v):
    """The type and the text of an expression's value."""
    if isinstance(v, lldb.SBValue):
        return shown_type(v), summary(v, None)
    if isinstance(v, Case):
        return "enum", v.name
    if isinstance(v, bool):
        return "Bool", "true" if v else "false"
    if isinstance(v, str):
        return "String", quoted(v)
    if isinstance(v, float):
        return "Float", repr(v)
    return shown_type(v), "null" if v is None else str(v)


# --------------------------------------------------------------- commands


def evaluate(debugger, command, context, result, _):
    """`dovy_eval EXPRESSION`: a line of JSON, for `dovy dap`. A value in
    the program's memory is kept under a name of lldb's, `$0`, by which its
    elements are asked for."""
    try:
        frame = context.GetFrame()
        if not frame or not frame.IsValid():
            raise Problem("the program is not stopped")
        v = Evaluator(frame, command).value()
        kind, shown = text_of(v)
        answer = {"type": kind, "result": shown}
        if isinstance(v, lldb.SBValue):
            kept = v.Persist()
            if kept.IsValid() and (kept.GetName() or "").startswith("$"):
                answer["name"] = kept.GetName()
        result.PutCString(json.dumps(answer))
    except Problem as e:
        result.PutCString(json.dumps({"error": str(e)}))
    except Exception as e:
        result.PutCString(json.dumps({"error": "%s: %s" % (type(e).__name__, e)}))


# The condition of each breakpoint that has one, by its number.
CONDITIONS = {}


def holds(frame, location, *_):
    """Whether the program stops at a breakpoint: where its condition is
    true, and where it cannot be told."""
    at = location.GetBreakpoint()
    condition = CONDITIONS.get(at.GetID())
    if condition is None:
        return True
    try:
        return scalar(Evaluator(frame, condition).value()) is not False
    except Exception as e:
        print("The condition `%s` cannot be told: %s" % (condition, e))
        return True


def condition(debugger, command, context, result, _):
    """`dovy_condition {"ID": "EXPRESSION" or null}`."""
    for number, expression in json.loads(command).items():
        number = int(number)
        if expression is None:
            CONDITIONS.pop(number, None)
            continue
        at = debugger.GetSelectedTarget().FindBreakpointByID(number)
        if at.IsValid():
            CONDITIONS[number] = expression
            at.SetScriptCallbackFunction("%s.holds" % __name__)
    result.PutCString("{}")


# What the runtime calls where a program fails, by `fail` and by a check,
# and where its stack is full.
RAISED = ("dovy_rt_fail_value", "dovy_rt_trap_value", "dovy_rt_stack_overflow")
# The checks, by the numbers of `dovy_mir::TrapKind`.
CHECKS = {
    1: "integer overflow",
    2: "division by zero",
    3: "shift amount out of range",
    4: "the number does not fit in the type it is converted to: it is outside its range or has a fraction",
    5: "negative exponent in an integer power",
    6: "requirement failed",
    7: "assertion failed",
    8: "index out of range",
}
# The breakpoints at them, while the editor asks for them.
FAILURES = []


def failures(debugger, command, context, result, _):
    """`dovy_failures on|off`: whether the program stops where it fails."""
    target = debugger.GetSelectedTarget()
    while FAILURES:
        target.BreakpointDelete(FAILURES.pop())
    if command.strip() == "on":
        for name in RAISED:
            # At the function's first instruction, where its arguments are
            # still where the caller put them.
            for found in target.FindSymbols(name):
                at = target.BreakpointCreateBySBAddress(found.GetSymbol().GetStartAddress())
                if at.IsValid():
                    FAILURES.append(at.GetID())
    result.PutCString(json.dumps({"ids": FAILURES}))


def argument(frame, target):
    """The first argument of the function that `frame` is at the start of."""
    triple = target.GetTriple() or ""
    arm = triple.startswith("arm64") or triple.startswith("aarch64")
    return frame.FindRegister("x0" if arm else "rcx" if "windows" in triple else "rdi").GetValueAsUnsigned()


def failure(debugger, command, context, result, _):
    """`dovy_failure THREAD`: the message of the failure that the thread is
    at, and how many of its frames come before one whose source is there."""
    try:
        target = debugger.GetSelectedTarget()
        process = target.GetProcess()
        thread = process.GetThreadByID(int(command))
        top = thread.GetFrameAtIndex(0)
        name, given = top.GetFunctionName() or "", argument(top, target)
        if "fail_value" in name:
            error = lldb.SBError()
            at, n = (process.ReadPointerFromMemory(given + 8 * i, error) for i in (0, 1))
            if at & 1:
                text = at.to_bytes(8, "little")[1:n + 1]
            else:
                text = process.ReadMemory(at, min(n, 1 << 16), error) if n else b""
            text = (text or b"").decode("utf-8", "replace")
        elif "trap_value" in name:
            text = CHECKS.get(given & 0xFFFFFFFF, "check failed")
        else:
            text = "stack overflow"
        here = lambda f: os.path.isfile(f.GetLineEntry().GetFileSpec().fullpath or "")
        few = range(min(thread.GetNumFrames(), 64))
        skip = next((i for i in few if here(thread.GetFrameAtIndex(i))), 0)
        result.PutCString(json.dumps({"text": text, "skip": skip}))
    except Exception as e:
        result.PutCString(json.dumps({"error": "%s: %s" % (type(e).__name__, e)}))


def __lldb_init_module(debugger, _):
    def run(command):
        out = lldb.SBCommandReturnObject()
        debugger.GetCommandInterpreter().HandleCommand(command, out)
        return out.Succeeded()

    m = __name__
    # lldb before 17 chooses by the type's name only.
    if not run("type summary add --category dovy -e -v -F %s.summary --recognizer-function %s.told" % (m, m)):
        names = "|".join(KINDS)
        run('type summary add --category dovy -e -v -F %s.summary -x "^(String|Char|Float|f64|f32|(%s)(<.*>)?|.*[?]|[A-Z(].* [*])$"' % (m, names))
    if not run("type synthetic add --category dovy -l %s.Children --recognizer-function %s.opens" % (m, m)):
        run('type synthetic add --category dovy -l %s.Children -x "^(String|[(].*|(%s)(<.*>)?|.*[?])$"' % (m, "|".join(KINDS)))
    run("type category enable dovy")
    run("command script add -o -f %s.evaluate dovy_eval" % m)
    run("command script add -o -f %s.condition dovy_condition" % m)
    run("command script add -o -f %s.failures dovy_failures" % m)
    run("command script add -o -f %s.failure dovy_failure" % m)
