# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Exchanges data between `avro` and Apache's own library for Python.

    avro_reference.py PROGRAM

PROGRAM is `avro.dovy`, compiled. Apache's library reads the schema it gives,
data are made at random from it (the seed is fixed) and written by that
library, and the program reads each and writes it again: the bytes must be the
same. Data written under an older schema must be read as that library reads
them, the canonical forms and fingerprints of the schemas must be the same, and
cut data must be refused by both.
"""

import io
import json
import random
import subprocess
import sys

import avro.io
import avro.schema

PROGRAM = sys.argv[1]


def run(*lines):
    done = subprocess.run([PROGRAM], input="\n".join(lines) + "\n", capture_output=True, text=True, encoding="utf-8")
    assert done.returncode == 0, done.stderr
    return done.stdout.splitlines()


def fingerprint(schema):
    # Apache's library gives the eight bytes, the lowest first.
    return int.from_bytes(schema.fingerprint("CRC-64-AVRO"), "little", signed=True)


def write(schema, datum):
    out = io.BytesIO()
    avro.io.DatumWriter(schema).write(datum, avro.io.BinaryEncoder(out))
    return out.getvalue()


def read(schema, data, reader=None):
    source = io.BytesIO(data)
    datum = avro.io.DatumReader(schema, reader or schema).read(avro.io.BinaryDecoder(source))
    assert not source.read(1), "bytes left"
    return datum


def whole(bits, rng, signed=True):
    n = rng.getrandbits(rng.choice([1, 6, 7, 13, 14, bits])) & ((1 << bits) - 1)
    return n - (1 << bits) if signed and n >> (bits - 1) else n


# The fields whose Dovy type holds less than Avro's.
NARROW = {"wide": (32, False), "short": (16, False), "tiny": (8, True)}


def fill(schema, rng, field="", deep=0):
    kind = schema.type
    if kind in ("record", "error"):
        return {f.name: fill(f.type, rng, f.name, deep + 1) for f in schema.fields}
    if kind in ("union", "error_union"):
        return fill(rng.choice(schema.schemas), rng, field, deep)
    if kind == "array":
        return [fill(schema.items, rng, field, deep + 1) for _ in range(0 if deep > 8 else rng.randrange(4))]
    if kind == "map":
        return {f"key {k} \u00e9": fill(schema.values, rng, field, deep + 1) for k in range(rng.randrange(4))}
    if kind == "enum":
        return rng.choice(schema.symbols)
    if kind == "fixed":
        return rng.randbytes(schema.size)
    if kind == "null":
        return None
    if kind == "boolean":
        return rng.random() < 0.5
    if kind == "int":
        return whole(*(NARROW[field][:1] if field in NARROW else (32,)), rng, *NARROW.get(field, (32, True))[1:])
    if kind == "long":
        return whole(NARROW[field][0], rng, NARROW[field][1]) if field in NARROW else whole(64, rng)
    if kind == "string":
        return "".join(rng.choice("Dovy \u00e9\u20ac\U0001f600") for _ in range(rng.choice([0, 1, 5, 100])))
    if kind == "bytes":
        return rng.randbytes(rng.choice([0, 1, 5, 100]))
    assert kind in ("float", "double"), kind
    return rng.choice([0.0, -0.0, 1.5, -2.25, float("inf"), rng.randrange(1 << 20) / 8.0])


rng = random.Random(1)
text, canonical, fp, newer = run("schema")
schema = avro.schema.parse(text)
assert schema.canonical_form == canonical, f"{schema.canonical_form}\n{canonical}"
assert fingerprint(schema) == int(fp), f"{fingerprint(schema)} {fp}"

written = [write(schema, fill(schema, rng)) for _ in range(400)]
answers = run("echo", *[w.hex() for w in written])
assert len(answers) == len(written)
for w, answer in zip(written, answers):
    assert answer == w.hex(), f"{read(schema, w)}\n{w.hex()}\n{answer}"

# Cut data: refused by both.
cut = [w[: rng.randrange(len(w))] for w in written for _ in range(2)]
refused = 0
for w, answer in zip(cut, run("echo", *[w.hex() for w in cut])):
    try:
        read(schema, w)
    except Exception:  # Apache's library fails in several ways here.
        assert answer.startswith("error"), f"{w.hex()}: {answer}"
        refused += 1
assert refused == len(cut), f"{refused} of {len(cut)}"

# Data of an older program, read as Apache's library resolves them.
older = json.dumps({"type": "record", "name": "Newer", "fields": [
    {"name": "count", "type": "int"},
    {"name": "gone", "type": {"type": "map", "values": ["null", "string", {"type": "array", "items": "long"}]}},
    {"name": "tags", "type": {"type": "array", "items": "long"}},
    {"name": "at", "type": {"type": "record", "name": "Point", "fields": [
        {"name": "y", "type": "float"}, {"name": "z", "type": {"type": "fixed", "name": "Id", "size": 4}}, {"name": "x", "type": "int"}]}},
    {"name": "name", "type": "string"},
    {"name": "ratio", "type": "float"},
]})
theirs, ours = avro.schema.parse(older), avro.schema.parse(newer)
sent = [write(theirs, fill(theirs, rng)) for _ in range(200)]
for w, answer in zip(sent, run("resolve", older, *[w.hex() for w in sent])):
    expected = write(ours, read(theirs, w, ours)).hex()
    assert answer == expected, f"{read(theirs, w, ours)}\n{expected}\n{answer}"

# Schemas no Dovy type gives, with namespaces, aliases, defaults and fixed. No
# `fixed` is named twice: Apache's Python library writes its definition again
# in the canonical form, where the specification and its Java library name it.
others = [
    {"type": "record", "name": "org.dovy.Node", "doc": "a list", "aliases": ["Old"], "fields": [
        {"name": "id", "type": {"type": "fixed", "name": "Id", "size": 16}},
        {"name": "kind", "type": {"type": "enum", "name": "io.dovy.Kind", "symbols": ["A", "B"], "default": "A"}, "order": "ignore"},
        {"name": "again", "type": "io.dovy.Kind"},
        {"name": "next", "type": ["null", "Node"], "default": None}]},
    {"type": "map", "values": ["string", "null", "double", {"type": "array", "items": ["int", "string"]}]},
    {"type": "array", "items": {"type": "record", "name": "a.b.C", "namespace": "ignored", "fields": [
        {"name": "f", "type": {"type": "record", "name": "D", "fields": [{"name": "s", "type": {"type": "string"}}]}},
        {"name": "g", "type": "D"}, {"name": "h", "type": "a.b.D"}]}},
    "bytes", ["long", "null"],
]
data = 0
for other in others:
    other = json.dumps(other)
    parsed = avro.schema.parse(other)
    many = [write(parsed, fill(parsed, rng)) for _ in range(50)]
    canonical, fp, *answers = run("any", other, *[w.hex() for w in many])
    assert parsed.canonical_form == canonical, f"{parsed.canonical_form}\n{canonical}"
    assert fingerprint(parsed) == int(fp), other
    assert answers == [w.hex() for w in many], other
    data += len(many)
print(f"{len(written)} data the same both ways, {refused} cut ones refused by both, {len(sent)} read from an older"
      f" schema, {data} under {len(others)} other schemas")
