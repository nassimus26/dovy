# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Exchanges messages between `proto` and Google's own implementation.

    reference.py PROGRAM [speed]

PROGRAM is `reference.dovy`, compiled. Its schema text is read into a
descriptor, messages are filled at random from it (the seed is fixed) and
written by Google's library, and the program reads each and writes it again:
the bytes must be the same, and mean the same to Google's library. Cut
messages must be refused by both or by neither, except those without a message
that a Dovy type requires.
"""

import random
import re
import subprocess
import sys
import time

from google.protobuf import descriptor_pb2 as pb
from google.protobuf import descriptor_pool, message, message_factory
from google.protobuf import duration_pb2, timestamp_pb2  # noqa: F401

PROGRAM = sys.argv[1]
F = pb.FieldDescriptorProto
SCALARS = {
    "int32": F.TYPE_INT32, "int64": F.TYPE_INT64, "uint32": F.TYPE_UINT32, "uint64": F.TYPE_UINT64,
    "bool": F.TYPE_BOOL, "string": F.TYPE_STRING, "bytes": F.TYPE_BYTES, "double": F.TYPE_DOUBLE, "float": F.TYPE_FLOAT,
}


def run(*lines):
    done = subprocess.run([PROGRAM], input="\n".join(lines) + "\n", capture_output=True, text=True)
    assert done.returncode == 0, done.stderr
    return done.stdout


def descriptor(text):
    """The file a `.proto` text describes: the part of the language that
    `proto.schemaOf` writes."""
    file = pb.FileDescriptorProto(name="reference.proto", syntax="proto3")
    words = re.findall(r'"[^"]*"|[\w.]+|[^\s\w]', re.sub(r"//.*", "", text))
    at = 0

    def take(expected=None):
        nonlocal at
        word = words[at]
        assert expected in (None, word), f"{word} where {expected} is expected"
        at += 1
        return word

    enums = set(re.findall(r"enum (\w+)", text))

    def typed(field, name):
        if name in SCALARS:
            field.type = SCALARS[name]
        else:
            field.type = F.TYPE_ENUM if name in enums else F.TYPE_MESSAGE
            field.type_name = "." + name if name.startswith("google.") else name

    def enum(out):
        out.name = take()
        take("{")
        while words[at] != "}":
            value = out.value.add(name=take())
            take("=")
            value.number = int(take())
            take(";")
        take("}")

    def body(out, oneof=None):
        take("{")
        optional = []
        while words[at] != "}":
            word = take()
            if word == "message":
                inner = out.nested_type.add(name=take())
                body(inner)
                continue
            if word == "enum":
                enum(out.enum_type.add())
                continue
            if word == "oneof":
                out.oneof_decl.add(name=take())
                body(out, len(out.oneof_decl) - 1)
                continue
            field = out.field.add(label=F.LABEL_OPTIONAL)
            if oneof is not None:
                field.oneof_index = oneof
            if word == "map":
                take("<")
                key = take()
                take(",")
                value = take()
                take(">")
                field.name = take()
                entry = out.nested_type.add(name="".join(p.capitalize() for p in field.name.split("_")) + "Entry")
                entry.options.map_entry = True
                typed(entry.field.add(name="key", number=1, label=F.LABEL_OPTIONAL), key)
                typed(entry.field.add(name="value", number=2, label=F.LABEL_OPTIONAL), value)
                field.label = F.LABEL_REPEATED
                field.type = F.TYPE_MESSAGE
                field.type_name = entry.name
            else:
                if word == "repeated":
                    field.label = F.LABEL_REPEATED
                    word = take()
                elif word == "optional":
                    field.proto3_optional = True
                    optional.append(field)
                    word = take()
                typed(field, word)
                field.name = take()
            take("=")
            field.number = int(take())
            take(";")
        take("}")
        for field in optional:
            field.oneof_index = len(out.oneof_decl)
            out.oneof_decl.add(name="_" + field.name)

    while at < len(words):
        word = take()
        if word == "syntax":
            take("=")
            take('"proto3"')
            take(";")
        elif word == "package":
            file.package = take()
            take(";")
        elif word == "import":
            file.dependency.append(take().strip('"'))
            take(";")
        elif word == "enum":
            enum(file.enum_type.add())
        else:
            assert word == "message", word
            body(file.message_type.add(name=take()))
    return file


def whole(bits, signed, rng):
    n = rng.getrandbits(rng.choice([1, 7, 14, bits]))
    n &= (1 << bits) - 1
    return n - (1 << bits) if signed and n >> (bits - 1) else n


def scalar(field, rng):
    kind = field.type
    if kind == F.TYPE_ENUM:
        return rng.choice(field.enum_type.values).number
    if kind == F.TYPE_INT32:
        return whole(32, True, rng)
    if kind == F.TYPE_INT64:
        return whole(64, True, rng)
    if kind == F.TYPE_UINT32:
        # The field is a `u16` there.
        return whole(16, False, rng)
    if kind == F.TYPE_UINT64:
        return whole(64, False, rng)
    if kind == F.TYPE_BOOL:
        return rng.random() < 0.5
    if kind == F.TYPE_STRING:
        return "".join(rng.choice("The quick brown fox jumps over 13 lazy dogs. \u00e9\u20ac\U0001f600") for _ in range(rng.choice([0, 1, 5, 200])))
    if kind == F.TYPE_BYTES:
        return rng.randbytes(rng.choice([0, 1, 5, 200]))
    return rng.choice([0.0, -0.0, 1.5, -2.25, float("inf"), rng.randrange(1 << 20) / 8.0])


def repeated(field):
    # `label` is deprecated since version 6, which has `is_repeated`.
    return field.is_repeated if hasattr(field, "is_repeated") else field.label == F.LABEL_REPEATED


def fill(out, rng, most=5):
    kind = out.DESCRIPTOR
    if kind.full_name in ("google.protobuf.Timestamp", "google.protobuf.Duration"):
        sign = rng.choice([-1, 1])
        out.seconds = sign * rng.randrange(1 << 31)
        out.nanos = rng.randrange(1000000000) * (sign if kind.name == "Duration" else 1)
        return
    chosen = {o.name: rng.choice(o.fields).name for o in kind.oneofs if len(o.fields) > 1}
    for field in kind.fields:
        group = field.containing_oneof
        if group is not None and group.name in chosen:
            if chosen[group.name] != field.name:
                continue
        # `limit` has a default, which would be written back.
        elif group is not None and field.name != "limit" and rng.random() < 0.5:
            continue
        if field.message_type is not None and field.message_type.GetOptions().map_entry:
            held = getattr(out, field.name)
            value = field.message_type.fields_by_name["value"]
            for _ in range(rng.randrange(most)):
                key = scalar(field.message_type.fields_by_name["key"], rng)
                if value.message_type is not None:
                    held[key].SetInParent()
                    fill(held[key], rng)
                else:
                    held[key] = scalar(value, rng)
        elif repeated(field):
            for _ in range(rng.randrange(most)):
                if field.message_type is not None:
                    fill(getattr(out, field.name).add(), rng)
                else:
                    getattr(out, field.name).append(scalar(field, rng))
        elif field.message_type is not None:
            getattr(out, field.name).SetInParent()
            fill(getattr(out, field.name), rng)
        else:
            setattr(out, field.name, scalar(field, rng))


def best(bytes_, times, work):
    rate = 0.0
    for _ in range(5):
        start = time.perf_counter()
        for _ in range(times):
            work()
        rate = max(rate, bytes_ * times / (time.perf_counter() - start) / 1e6)
    return round(rate)


pool = descriptor_pool.DescriptorPool()
for known in (timestamp_pb2, duration_pb2):
    pool.AddSerializedFile(known.DESCRIPTOR.serialized_pb)
pool.Add(descriptor(run("schema")))
Everything = message_factory.GetMessageClass(pool.FindMessageTypeByName("reference.Everything"))

if sys.argv[2:] == ["speed"]:
    # Google's library is compiled C behind Python here, and its messages keep
    # their fields packed: the program must stay within a fixed factor of it,
    # wide enough for a loaded machine and narrow enough for a mistake that
    # makes it slower with the size of the message.
    big = Everything()
    fill(big, random.Random(3), 400)
    data = big.SerializeToString(deterministic=True)
    theirs = {"encode": best(len(data), 200, big.SerializeToString),
              "decode": best(len(data), 200, lambda: Everything.FromString(data))}
    ours = {name: int(rate) for name, rate in (line.split() for line in run("speed", data.hex()).splitlines())}
    print(f"MB/s for a message of {len(data)} bytes: Google's library {theirs}, Dovy {ours}")
    for name, rate in ours.items():
        assert rate * 40 > theirs[name.split(".")[1]], f"{name} is more than 40 times slower than Google's library"
    sys.exit()

rng = random.Random(1)
sent = []
for _ in range(400):
    x = Everything()
    fill(x, rng)
    sent.append(x)
written = [x.SerializeToString(deterministic=True) for x in sent]
answers = run("echo", *[w.hex() for w in written]).splitlines()
assert len(answers) == len(sent)
proto_size = binary_size = 0
for x, w, answer in zip(sent, written, answers):
    assert not answer.startswith("error"), f"{answer}\n{x}"
    back, size = answer.split()
    back = bytes.fromhex(back)
    assert Everything.FromString(back) == x, f"read back otherwise:\n{x}"
    assert back == w, f"other bytes for\n{x}\n{w.hex()}\n{back.hex()}"
    proto_size += len(w)
    binary_size += int(size)
assert binary_size < proto_size, f"Dovy binary takes {binary_size} bytes, Protocol Buffers {proto_size}"

# Cut and changed messages: refused on both sides or on neither.
damaged = []
for w in written[:60]:
    for _ in range(10):
        damaged.append(w[: rng.randrange(len(w))])
agreed = refused = 0
for w, answer in zip(damaged, run("echo", *[w.hex() or "00" for w in damaged]).splitlines()):
    try:
        Everything.FromString(w or b"\0")
        theirs = True
    except message.DecodeError:
        theirs = False
    ours = not answer.startswith("error")
    # A message a Dovy field needs and cannot make up is an error.
    if theirs and answer.endswith("is missing"):
        continue
    assert ours == theirs, f"{w.hex()}: {answer}, and Google's library {'reads' if theirs else 'refuses'} it"
    refused += not ours
print(f"{len(sent)} messages the same both ways, {refused} of {len(damaged)} cut ones refused by both;"
      f" {proto_size} bytes, {binary_size} in Dovy binary")
