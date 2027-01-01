# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Generate products/broker/broker/src/messages.dovy from Kafka's message schemas.

Kafka describes every request and response of its protocol in JSON files
(`clients/src/main/resources/common/message/*.json`, also inside the
`kafka-clients` jar). This script reads them and writes, for each message
listed in MESSAGES, a Dovy value with every field of every version, and a
function reading it and one writing it in any version, flexible versions
(KIP-482) and tagged fields included. The handlers in server.dovy work on
these values, so a version the broker lists is read and written exactly
as Kafka defines it.

    unzip kafka-clients-4.4.0.jar 'common/message/*.json' -d /tmp/k
    python3 products/broker/tools/kafka_messages.py /tmp/k/common/message

Run it again when a Kafka release adds versions; the output is committed.
"""

import json
import os
import re
import sys

# The messages generated, request and response each.
MESSAGES = [
    "ApiVersions", "Metadata", "Produce", "Fetch", "ListOffsets",
    "FindCoordinator", "DescribeCluster", "ListTransactions",
    "DescribeTransactions", "DescribeProducers", "OffsetCommit",
    "OffsetFetch", "JoinGroup", "SyncGroup", "Heartbeat", "LeaveGroup",
    "DescribeGroups", "ListGroups", "CreateTopics", "DeleteTopics",
    "DeleteRecords", "InitProducerId", "AddPartitionsToTxn",
    "AddOffsetsToTxn", "EndTxn", "TxnOffsetCommit", "DescribeConfigs",
    "CreatePartitions", "AlterConfigs", "IncrementalAlterConfigs",
    "DeleteGroups", "OffsetDelete", "DescribeAcls", "CreateAcls",
    "DeleteAcls", "ElectLeaders", "DescribeUserScramCredentials",
    "AlterUserScramCredentials", "DescribeLogDirs", "SaslHandshake",
    "SaslAuthenticate",
]

KEYWORDS = {
    "type", "value", "match", "in", "is", "as", "where", "fun", "let", "var",
    "if", "else", "for", "while", "return", "class", "enum", "trait", "shared",
    "test", "pub", "internal", "const", "static", "select", "async", "await",
    "then", "not", "and", "or", "true", "false", "null", "self", "override",
    "import", "extend", "by", "get", "set", "field", "lazy", "inout", "seq",
    "yield", "use", "break", "continue", "protected", "after", "from", "loop",
}


def load(path):
    text = open(path).read()
    text = re.sub(r"^\s*//.*$", "", text, flags=re.M)
    return json.loads(text)


class Versions:
    def __init__(self, spec):
        spec = (spec or "none").strip()
        if spec == "none":
            self.lo, self.hi = 1, 0
        elif spec.endswith("+"):
            self.lo, self.hi = int(spec[:-1]), None
        elif "-" in spec:
            a, b = spec.split("-")
            self.lo, self.hi = int(a), int(b)
        else:
            self.lo = self.hi = int(spec)

    def empty(self):
        return self.hi is not None and self.hi < self.lo

    def cond(self, known=None, v="v"):
        """A Dovy condition on the version, or None when always true. What
        `known`, the versions that reach the test, already says is left out:
        the compiler reports a test whose answer it knows."""
        if self.empty():
            return "false"
        parts = []
        if self.lo > (known.lo if known else 0):
            parts.append(f"{v} >= {self.lo}")
        if self.hi is not None and not (known and known.hi is not None and known.hi <= self.hi):
            parts.append(f"{v} <= {self.hi}")
        return " and ".join(parts) if parts else None

    def within(self, known):
        """The versions of both."""
        out = Versions("0+")
        out.lo = max(self.lo, known.lo)
        ends = [h for h in (self.hi, known.hi) if h is not None]
        out.hi = min(ends) if ends else None
        return out


def camel(name):
    n = name[0].lower() + name[1:]
    if n in KEYWORDS:
        n += "Field"
    return n


class Gen:
    def __init__(self, schema):
        self.s = schema
        self.name = schema["name"]
        self.flex = Versions(schema.get("flexibleVersions", "none"))
        self.structs = []          # (dovy name, fields)
        self.common = {c["name"]: c["fields"] for c in schema.get("commonStructs", [])}
        self.names = {}            # struct type name -> dovy name

    def struct_name(self, t):
        if t not in self.names:
            self.names[t] = self.name + t
        return self.names[t]

    def collect(self, fields):
        for f in fields:
            t = f["type"]
            base = t[2:] if t.startswith("[]") else t
            sub = f.get("fields") or self.common.get(base)
            if sub is not None and base not in ("int8", "int16", "int32", "int64", "string", "bytes", "bool", "uuid", "uint16", "records", "float64"):
                dn = self.struct_name(base)
                if not any(n == dn for n, _ in self.structs):
                    self.structs.append((dn, sub))
                    self.collect(sub)

    def is_struct(self, base):
        return base in self.names

    def dtype(self, f):
        t = f["type"]
        nullable = not Versions(f.get("nullableVersions")).empty()
        if t.startswith("[]"):
            base = t[2:]
            inner = self.struct_name(base) if self.is_struct(base) else self.prim(base)
            return f"List<{inner}>" + ("?" if nullable else "")
        if self.is_struct(t):
            return self.struct_name(t) + ("?" if nullable else "")
        if t == "records":
            return "Bytes?"
        return self.prim(t) + ("?" if nullable and t in ("string", "bytes") else "")

    def prim(self, t):
        return {
            "int8": "Int", "int16": "Int", "int32": "Int", "int64": "Int",
            "uint16": "Int", "bool": "Bool", "string": "String",
            "bytes": "Bytes", "uuid": "Bytes", "float64": "f64",
        }[t]

    def default(self, f):
        t = f["type"]
        d = f.get("default")
        nullable = not Versions(f.get("nullableVersions")).empty()
        if t.startswith("[]"):
            if d == "null":
                return "null"
            return "[]"
        if self.is_struct(t):
            return "null" if nullable else f"{self.struct_name(t)}()"
        if t == "records":
            return "null"
        if d == "null":
            return "null"
        if t in ("int8", "int16", "int32", "int64", "uint16"):
            if d is None or d == "":
                return "0"
            return str(int(str(d), 0))
        if t == "float64":
            return str(float(d)) if d is not None else "0.0"
        if t == "bool":
            return "true" if str(d).lower() == "true" else "false"
        if t == "string":
            return json.dumps(d if d is not None else "")
        if t in ("bytes", "uuid"):
            return "Bytes.zeros(16)" if t == "uuid" else "Bytes.empty()"
        raise ValueError(t)

    def when_flexible(self, block, top):
        """The lines `block`, of a version that is flexible: a message that
        always or never is asks nothing."""
        if top and self.flex.empty():
            return []
        if top and self.flex.cond() is None:
            return [line[4:] for line in block]
        return ["    if flex {"] + block + ["    }"]

    def finished(self, L):
        """The lines of a function, without a `flex` that nothing reads."""
        named = [i for i, line in enumerate(L) if line.startswith("    let flex = ")]
        if named and not any(re.search(r"\bflex\b", line) for line in L[named[0] + 1:]):
            del L[named[0]]
        return L

    def flexible(self, top):
        """The versions known where one is flexible. In a structure's reader
        and writer `flex` is only a parameter."""
        return self.flex if top and not self.flex.empty() else Versions("0+")

    # --- reading ---

    def read_value(self, f, out, ind, known):
        """Lines reading field f into `out`, reached by the versions `known`."""
        t = f["type"]
        sfx = f["name"]
        nv = Versions(f.get("nullableVersions"))
        nullable_cond = nv.cond(known)
        L = []
        if t.startswith("[]"):
            base = t[2:]
            item = self.struct_name(base) if self.is_struct(base) else self.prim(base)
            L.append(f"{ind}let n{sfx} = r.arrayCount(flex)")
            L.append(f"{ind}var items{sfx} = List<{item}>()")
            L.append(f"{ind}for _ in 0..<n{sfx} {{")
            L.append(f"{ind}    items{sfx}.add({self.read_scalar(base)})")
            L.append(f"{ind}}}")
            if not nv.empty():
                null = f"n{sfx} < 0" + (f" and {nullable_cond}" if nullable_cond else "")
                L.append(f"{ind}{out} = if {null} {{ null }} else {{ items{sfx} }}")
            else:
                L.append(f"{ind}{out} = items{sfx}")
            return L
        if self.is_struct(t):
            if not nv.empty():
                L.append(f"{ind}if r.int8() < 0 {{")
                L.append(f"{ind}    {out} = null")
                L.append(f"{ind}}} else {{")
                L.append(f"{ind}    {out} = {self.read_scalar(t)}")
                L.append(f"{ind}}}")
            else:
                L.append(f"{ind}{out} = {self.read_scalar(t)}")
            return L
        if t in ("string", "bytes", "records") and (not nv.empty() or t == "records"):
            fn = "String" if t == "string" else "Bytes"
            L.append(f"{ind}{out} = r.flexNullable{fn}(flex)")
            return L
        L.append(f"{ind}{out} = {self.read_scalar(t)}")
        return L

    def read_scalar(self, t):
        if self.is_struct(t):
            return f"read{self.struct_name(t)}(r, v, flex)"
        return {
            "int8": "r.int8()", "int16": "r.int16()", "int32": "r.int32()",
            "int64": "r.int64()", "uint16": "r.uint16()", "bool": "r.bool()",
            "string": "r.flexString(flex)", "bytes": "r.flexBytes(flex)",
            "uuid": "r.uuid()", "float64": "r.float64()", "records": "r.flexNullableBytes(flex)",
        }[t]

    def reader(self, dn, fields, top):
        L = []
        sig = f"internal fun read{dn}(r: Reader, v: Int" + ("" if top else ", flex: Bool") + f"): {dn} {{"
        L.append(sig)
        if top:
            c = self.flex.cond()
            L.append(f"    let flex = {c if c else 'true'}")
        flexible = self.flexible(top)
        L.append(f"    var m = {dn}()")
        tagged = []
        for f in fields:
            vs = Versions(f.get("versions"))
            if vs.empty():
                continue
            if "tag" in f:
                tagged.append(f)
                continue
            c = vs.cond()
            ind = "    "
            if c:
                L.append(f"    if {c} {{")
                ind = "        "
            L.extend(self.read_value(f, f"m.{camel(f['name'])}", ind, vs))
            if c:
                L.append("    }")
        head, L = L, []
        L.append("        let count = r.uvarint()")
        L.append("        for _ in 0..<count {")
        L.append("            let tag = r.uvarint()" if tagged else "            _ = r.uvarint()")
        L.append("            let end = r.tagEnd(r.uvarint())")
        if tagged:
            L.append("            match tag {")
            for f in tagged:
                tv = Versions(f.get("taggedVersions"))
                c = tv.cond(flexible)
                L.append(f"                {f['tag']} -> {{")
                ind = "                    "
                if c:
                    L.append(f"{ind}if {c} {{")
                    ind += "    "
                L.extend(self.read_value(f, f"m.{camel(f['name'])}", ind, tv.within(flexible)))
                if c:
                    L.append("                    }")
                L.append("                }")
            L.append("                else -> {}")
            L.append("            }")
        L.append("            if not r.tagDone(end) {")
        L.append("                break")
        L.append("            }")
        L.append("        }")
        L = head + self.when_flexible(L, top)
        L.append("    return m")
        L.append("}")
        return self.finished(L)

    # --- writing ---

    def write_value(self, f, val, ind, w="w"):
        t = f["type"]
        sfx = f["name"]
        nv = Versions(f.get("nullableVersions"))
        L = []
        if t.startswith("[]"):
            base = t[2:]
            src = val
            if not nv.empty():
                L.append(f"{ind}let list{sfx} = {val}")
                L.append(f"{ind}if list{sfx} == null {{")
                L.append(f"{ind}    {w}.flexCount(-1, flex)")
                L.append(f"{ind}}} else {{")
                L.append(f"{ind}    {w}.flexCount(list{sfx}.count, flex)")
                L.append(f"{ind}    for item in list{sfx} {{")
                L.append(f"{ind}        {self.write_scalar(base, 'item', w)}")
                L.append(f"{ind}    }}")
                L.append(f"{ind}}}")
                return L
            L.append(f"{ind}{w}.flexCount({src}.count, flex)")
            L.append(f"{ind}for item in {src} {{")
            L.append(f"{ind}    {self.write_scalar(base, 'item', w)}")
            L.append(f"{ind}}}")
            return L
        if self.is_struct(t):
            if not nv.empty():
                L.append(f"{ind}let s{sfx} = {val}")
                L.append(f"{ind}if s{sfx} == null {{")
                L.append(f"{ind}    {w}.int8(-1)")
                L.append(f"{ind}}} else {{")
                L.append(f"{ind}    {w}.int8(1)")
                L.append(f"{ind}    {self.write_scalar(t, 's' + sfx, w)}")
                L.append(f"{ind}}}")
            else:
                L.append(f"{ind}{self.write_scalar(t, val, w)}")
            return L
        if t in ("string", "bytes", "records") and (not nv.empty() or t == "records"):
            fn = "String" if t == "string" else "Bytes"
            L.append(f"{ind}{w}.flexNullable{fn}({val}, flex)")
            return L
        L.append(f"{ind}{self.write_scalar(t, val, w)}")
        return L

    def write_scalar(self, t, val, w="w"):
        if self.is_struct(t):
            return f"write{self.struct_name(t)}({w}, v, flex, {val})"
        return {
            "int8": f"{w}.int8({val})", "int16": f"{w}.int16({val})", "int32": f"{w}.int32({val})",
            "int64": f"{w}.int64({val})", "uint16": f"{w}.int16({val})", "bool": f"{w}.bool({val})",
            "string": f"{w}.flexString({val}, flex)", "bytes": f"{w}.flexBytes({val}, flex)",
            "uuid": f"{w}.uuid({val})", "float64": f"{w}.float64({val})",
            "records": f"{w}.flexNullableBytes({val}, flex)",
        }[t]

    def writer(self, dn, fields, top):
        L = []
        sig = f"internal fun write{dn}(w: Writer, v: Int" + ("" if top else ", flex: Bool") + f", m: {dn}) {{"
        L.append(sig)
        if top:
            c = self.flex.cond()
            L.append(f"    let flex = {c if c else 'true'}")
        tagged = []
        for f in fields:
            vs = Versions(f.get("versions"))
            if vs.empty():
                continue
            if "tag" in f:
                tagged.append(f)
                continue
            c = vs.cond()
            ind = "    "
            if c:
                L.append(f"    if {c} {{")
                ind = "        "
            L.extend(self.write_value(f, f"m.{camel(f['name'])}", ind))
            if c:
                L.append("    }")
        head, L = L, []
        if not tagged:
            L.append("        w.uvarint(0)")
        else:
            L.append("        var tags = List<(Int, Bytes)>()")
            for f in tagged:
                tv = Versions(f.get("taggedVersions"))
                c = tv.cond(self.flexible(top))
                cond = f"m.{camel(f['name'])} != {dn}().{camel(f['name'])}"
                if c:
                    cond = f"({c}) and {cond}"
                L.append(f"        if {cond} {{")
                L.append("            let t = Writer()")
                L.extend(self.write_value(f, f"m.{camel(f['name'])}", "            ", "t"))
                L.append(f"            tags.add(({f['tag']}, t.toBytes()))")
                L.append("        }")
            L.append("        w.uvarint(tags.count)")
            L.append("        for (tag, bytes) in tags {")
            L.append("            w.uvarint(tag)")
            L.append("            w.uvarint(bytes.count)")
            L.append("            w.raw(bytes)")
            L.append("        }")
        L = head + self.when_flexible(L, top)
        L.append("}")
        return self.finished(L)

    def value(self, dn, fields):
        L = [f"internal value {dn}("]
        for f in fields:
            if Versions(f.get("versions")).empty():
                continue
            L.append(f"    {camel(f['name'])}: {self.dtype(f)} = {self.default(f)},")
        L.append(")")
        return L

    def generate(self):
        fields = self.s["fields"]
        self.collect(fields)
        out = [f"// {self.name}: versions {self.s['validVersions']}, flexible {self.s.get('flexibleVersions', 'none')}.", ""]
        out += self.value(self.name, fields) + [""]
        for dn, fs in self.structs:
            out += self.value(dn, fs) + [""]
        out += self.reader(self.name, fields, True) + [""]
        for dn, fs in self.structs:
            out += self.reader(dn, fs, False) + [""]
        out += self.writer(self.name, fields, True) + [""]
        for dn, fs in self.structs:
            out += self.writer(dn, fs, False) + [""]
        return out


def main():
    src = sys.argv[1]
    here = os.path.dirname(os.path.abspath(__file__))
    target = os.path.join(here, "..", "broker", "src", "messages.dovy")
    out = [
        "// Copyright (c) 2026 Nassim MOUALEK",
        "// SPDX-License-Identifier: MIT OR Apache-2.0",
        "",
        "// Generated by products/broker/tools/kafka_messages.py from Kafka 4.4's message",
        "// schemas. Do not edit: run the script again.",
        "",
    ]
    for m in MESSAGES:
        for kind in ("Request", "Response"):
            out += Gen(load(os.path.join(src, m + kind + ".json"))).generate()
    open(target, "w").write("\n".join(out).rstrip() + "\n")
    print("wrote", os.path.normpath(target))


if __name__ == "__main__":
    main()
