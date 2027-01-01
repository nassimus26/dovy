#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes src/std/time/tzdata.dovy: the IANA time-zone database the `time`
package embeds (chapter 17.6), from the compiled TZif files of a zoneinfo
directory (RFC 8536).

    python3 tools/tzdata/gen.py [zoneinfo directory, default /usr/share/zoneinfo]

Each zone becomes one string: its POSIX TZ rule for the times after its
last transition, its local time types and its transitions, as numbers in a
variable-length encoding of printable characters (see `__tzNumber` in
src/std/time/zone.dovy). Transitions that the POSIX rule gives anyway are
left out, and the result is checked against the full files at every
transition from 1800 to 2100. Zones with the same data share it; names
that are links resolve to the same entry.
"""

import hashlib
import os
import struct
import sys

# A number is little-endian base 32: digits before the last from `]`
# (0x5D) to `|` (0x7C), the last from `(` (0x28) to `G` (0x47). Neither
# range holds `"`, `$` or `\`, so the literal needs no escapes. Signed
# numbers are zigzag-encoded.
TERM, CONT = 0x28, 0x5D


def unsigned(n):
    assert n >= 0
    out = []
    while n >= 32:
        out.append(chr(CONT + n % 32))
        n //= 32
    out.append(chr(TERM + n))
    return "".join(out)


def signed(n):
    return unsigned(n * 2 if n >= 0 else -n * 2 - 1)


SKIP = {"posixrules", "localtime", "Factory", "+VERSION", "leapseconds", "tzdata.zi", "leap-seconds.list", "SECURITY"}


def zone_files(root):
    for d, dirs, files in os.walk(root):
        rel = os.path.relpath(d, root)
        if rel.split(os.sep)[0] in ("posix", "right"):
            continue
        for f in files:
            if f in SKIP or f.endswith(".tab") or f.endswith(".zi"):
                continue
            path = os.path.join(d, f)
            name = os.path.relpath(path, root).replace(os.sep, "/")
            with open(path, "rb") as fh:
                data = fh.read()
            if data[:4] == b"TZif":
                yield name, data


def parse_tzif(b):
    """(transitions [(time, type)], types [(utoff, isdst, abbr)], footer)."""
    version = b[4]
    counts = struct.unpack(">6l", b[20:44])
    isut, isstd, leap, tc, ty, ch = counts
    if version == 0:
        raise ValueError("version 1 files are not supported")
    off = 44 + tc * 5 + ty * 6 + ch + leap * 8 + isstd + isut
    isut, isstd, leap, tc, ty, ch = struct.unpack(">6l", b[off + 20 : off + 44])
    p = off + 44
    times = struct.unpack(f">{tc}q", b[p : p + tc * 8])
    p += tc * 8
    idx = b[p : p + tc]
    p += tc
    raw = []
    for _ in range(ty):
        utoff, isdst, ai = struct.unpack(">lBB", b[p : p + 6])
        raw.append((utoff, isdst, ai))
        p += 6
    chars = b[p : p + ch]
    p += ch + leap * 12 + isstd + isut
    footer = b[p:].strip(b"\n").decode()
    types = []
    for utoff, isdst, ai in raw:
        end = chars.index(b"\0", ai)
        types.append((utoff, isdst, chars[ai:end].decode()))
    return [(t, i) for t, i in zip(times, idx)], types, footer


# The POSIX TZ rule, as the Dovy code reads it.


def parse_offset(s, i, sign_default=1):
    sign = 1
    if i < len(s) and s[i] in "+-":
        sign = -1 if s[i] == "-" else 1
        i += 1
    parts = [0, 0, 0]
    k = 0
    while k < 3:
        start = i
        while i < len(s) and s[i].isdigit():
            i += 1
        parts[k] = int(s[start:i]) if i > start else 0
        k += 1
        if i < len(s) and s[i] == ":":
            i += 1
        else:
            break
    return sign * (parts[0] * 3600 + parts[1] * 60 + parts[2]), i


def parse_name(s, i):
    if s[i] == "<":
        end = s.index(">", i)
        return s[i + 1 : end], end + 1
    start = i
    while i < len(s) and s[i].isalpha():
        i += 1
    return s[start:i], i


def parse_rule(s, i):
    if s[i] == "M":
        j = i + 1
        parts = []
        for _ in range(3):
            start = j
            while j < len(s) and s[j].isdigit():
                j += 1
            parts.append(int(s[start:j]))
            if j < len(s) and s[j] == ".":
                j += 1
        kind, a = ("M", tuple(parts)), j
    elif s[i] == "J":
        j = i + 1
        start = j
        while j < len(s) and s[j].isdigit():
            j += 1
        kind, a = ("J", int(s[start:j])), j
    else:
        j = i
        start = j
        while j < len(s) and s[j].isdigit():
            j += 1
        kind, a = ("N", int(s[start:j])), j
    time = 7200
    if a < len(s) and s[a] == "/":
        time, a = parse_offset(s, a + 1)
    return (kind, time), a


def parse_posix(s):
    std, i = parse_name(s, 0)
    off, i = parse_offset(s, i)
    std_off = -off
    if i >= len(s):
        return (std, std_off, None)
    dst, i = parse_name(s, i)
    dst_off = std_off + 3600
    if i < len(s) and s[i] != ",":
        off, i = parse_offset(s, i)
        dst_off = -off
    start, i = parse_rule(s, i + 1)
    end, i = parse_rule(s, i + 1)
    return (std, std_off, (dst, dst_off, start, end))


def days_from_civil(y, m, d):
    y = y - 1 if m <= 2 else y
    era = y // 400
    yoe = y - era * 400
    mp = m - 3 if m > 2 else m + 9
    doy = (153 * mp + 2) // 5 + d - 1
    doe = yoe * 365 + yoe // 4 - yoe // 100 + doy
    return era * 146097 + doe - 719468


def leap(y):
    return y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)


def rule_day(kind, y):
    tag, v = kind
    if tag == "J":
        d = v - 1
        if leap(y) and v >= 60:
            d += 1
        return days_from_civil(y, 1, 1) + d
    if tag == "N":
        return days_from_civil(y, 1, 1) + v
    m, w, wd = v
    first = days_from_civil(y, m, 1)
    dow = (first + 4) % 7  # 1970-01-01 was a Thursday; 0 = Sunday
    d = first + (wd - dow) % 7 + (w - 1) * 7
    mdays = [31, 29 if leap(y) else 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m - 1]
    while d >= first + mdays:
        d -= 7
    return d


def posix_type(rule, t):
    """(utoff, isdst, abbr) at instant t."""
    std, std_off, dst = rule
    if dst is None:
        return (std_off, 0, std)
    name, dst_off, (sk, st), (ek, et) = dst
    y = (t + std_off) // 86400
    year = civil_year(y)
    for yy in (year - 1, year, year + 1):
        s = rule_day(sk, yy) * 86400 + st - std_off
        e = rule_day(ek, yy) * 86400 + et - dst_off
        if s < e:
            if s <= t < e:
                return (dst_off, 1, name)
        else:
            # Southern hemisphere: daylight saving from s to the next
            # year's e.
            e2 = rule_day(ek, yy + 1) * 86400 + et - dst_off
            if s <= t < e2:
                return (dst_off, 1, name)
    return (std_off, 0, std)


def civil_year(days):
    z = days + 719468
    era = z // 146097
    doe = z - era * 146097
    yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
    doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
    mp = (5 * doy + 2) // 153
    m = mp + 3 if mp < 10 else mp - 9
    return yoe + era * 400 + (1 if m <= 2 else 0)


def lookup(trans, types, rule, t):
    if not trans or t < trans[0][0]:
        return types[0]
    lo, hi = 0, len(trans)
    while lo < hi:
        mid = (lo + hi) // 2
        if trans[mid][0] <= t:
            lo = mid + 1
        else:
            hi = mid
    i = lo - 1
    if i == len(trans) - 1 and rule is not None:
        return posix_type(rule, t)
    return types[trans[i][1]]


def trim(trans, types, footer):
    """Drop the trailing transitions the POSIX rule gives anyway, one at a
    time while the rule gives the same answers as the full data."""
    if not footer:
        return trans
    rule = parse_posix(footer)
    k = len(trans)
    while k > 1:
        since = trans[k - 2][0]
        samples = {since, since + 1}
        for t, _ in trans[k - 2 :]:
            samples.update((t - 1, t, t + 1))
        for d in range(since // 86400, since // 86400 + 366 * 3, 7):
            samples.add(d * 86400)
        candidate = trans[: k - 1]
        if any(lookup(trans, types, rule, t) != lookup(candidate, types, rule, t) for t in samples):
            break
        k -= 1
    return trans[:k]


def check(full, kept, types, footer):
    rule = parse_posix(footer) if footer else None
    samples = set()
    for t, _ in full:
        samples.update((t - 1, t, t + 1))
    for y in range(1800, 2101):
        for m in (1, 4, 7, 10):
            samples.add(days_from_civil(y, m, 1) * 86400)
    for t in sorted(samples):
        a = lookup(full, types, rule, t)
        b = lookup(kept, types, rule, t)
        assert a == b, (t, a, b)


def encode(trans, types, footer):
    # Types: only those used, renumbered.
    used = sorted({0} | {i for _, i in trans})
    renum = {o: n for n, o in enumerate(used)}
    abbrs = []
    for i in used:
        if types[i][2] not in abbrs:
            abbrs.append(types[i][2])
    out = [footer, "!", " ".join(abbrs), "!", unsigned(len(used))]
    for i in used:
        utoff, isdst, abbr = types[i]
        out.append(signed(utoff))
        out.append(unsigned(abbrs.index(abbr) * 2 + isdst))
    out.append(unsigned(len(trans)))
    prev = 0
    for t, i in trans:
        out.append(signed(t - prev))
        out.append(unsigned(renum[i]))
        prev = t
    return "".join(out)


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    root = os.path.dirname(os.path.dirname(here))
    zi = sys.argv[1] if len(sys.argv) > 1 else "/usr/share/zoneinfo"
    with open(os.path.join(zi, "+VERSION")) as f:
        version = f.read().strip()
    by_hash = {}
    entries = []
    names = {}
    dropped = kept_total = 0
    for name, data in sorted(zone_files(zi)):
        h = hashlib.sha256(data).hexdigest()
        if h not in by_hash:
            trans, types, footer = parse_tzif(data)
            kept = trim(trans, types, footer)
            check(trans, kept, types, footer)
            dropped += len(trans) - len(kept)
            kept_total += len(kept)
            for _, _, a in types:
                assert all(c.isalnum() or c in "+-" for c in a), (name, a)
            assert "!" not in footer and "\\" not in footer and '"' not in footer and "$" not in footer
            by_hash[h] = len(entries)
            entries.append(encode(kept, types, footer))
        names[name] = by_hash[h]
    out = [
        "// Copyright (c) 2026 Nassim MOUALEK",
        "// SPDX-License-Identifier: MIT OR Apache-2.0",
        "",
        f"// Generated by tools/tzdata/gen.py from the IANA time-zone database {version}: do not edit.",
        f"// {len(names)} names, {len(entries)} distinct zones, {kept_total} transitions",
        f"// ({dropped} more that the POSIX rules give). The format is read by zone.dovy.",
        "",
        "// The version of the IANA time-zone database embedded.",
        f'pub fun tzdataVersion(): String = "{version}"',
        "",
        "// Every zone name, sorted, separated by spaces.",
        'internal fun __tzNames(): String = "' + " ".join(sorted(names)) + '"',
        "",
        "// The data of zone `name`, or the empty string for an unknown name.",
        "internal fun __tzLookup(name: String): String = __tzData(match name {",
    ]
    for name in sorted(names):
        out.append(f'    "{name}" -> {names[name]}')
    out.append("    else -> -1")
    out.append("})")
    out.append("")
    out.append("fun __tzData(index: Int): String = match index {")
    for i, e in enumerate(entries):
        out.append(f'    {i} -> "{e}"')
    out.append('    else -> ""')
    out.append("}")
    out.append("")
    path = os.path.join(root, "src/std/time/tzdata.dovy")
    with open(path, "w") as f:
        f.write("\n".join(out))
    print(f"wrote {path}: {os.path.getsize(path)} bytes, {len(names)} names, {len(entries)} zones", file=sys.stderr)


if __name__ == "__main__":
    main()
