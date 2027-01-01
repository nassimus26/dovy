#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes src/compiler-rs/dovy_hir/src/unicode.dovy: the Unicode tables the prelude's
string functions read (chapter 2.3), from the Unicode Character Database
that Python's `unicodedata` carries.

Run it with the Python whose Unicode version the tables should have:
    python3 tools/unicode/gen.py
Each table is a string literal of fixed-width entries. A number is four
characters in base 52, digits from `(` (0x28) to `[` (0x5B), a range that
holds neither `"`, `$` nor `\\`, so the literal needs no escapes.
"""

import os
import sys
import unicodedata as ud

BASE, ZERO = 52, 0x28
BIAS = 3_000_000  # added to signed deltas


def num(n):
    assert 0 <= n < BASE ** 4, n
    out = []
    for _ in range(4):
        out.append(chr(ZERO + n % BASE))
        n //= BASE
    return "".join(reversed(out))


def entries(rows):
    return "".join("".join(num(x) for x in row) for row in rows)


ALL = range(0x110000)

# The General_Category values, in the order of the prelude's
# `__categoryNames`.
CATEGORIES = ["Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No", "Pc", "Pd", "Ps", "Pe", "Pi", "Pf",
              "Po", "Sm", "Sc", "Sk", "So", "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co", "Cn"]


def ranges(value):
    """Runs of equal `value(c)` over all code points: [(start, v)], the first
    starting at 0."""
    out = []
    prev = None
    for c in ALL:
        v = value(c)
        if v != prev:
            out.append((c, v))
            prev = v
    return out


# --- Grapheme cluster breaks (UAX #29) ------------------------------------

OTHER, CR, LF, CONTROL, EXTEND, ZWJ, RI, PREPEND, SPACING, L, V, T, LV, LVT, PICT = range(15)

OTHER_GRAPHEME_EXTEND = [
    (0x09BE, 0x09BE), (0x09D7, 0x09D7), (0x0B3E, 0x0B3E), (0x0B57, 0x0B57), (0x0BBE, 0x0BBE), (0x0BD7, 0x0BD7),
    (0x0CC2, 0x0CC2), (0x0CD5, 0x0CD6), (0x0D3E, 0x0D3E), (0x0D57, 0x0D57), (0x0DCF, 0x0DCF), (0x0DDF, 0x0DDF),
    (0x1B35, 0x1B35), (0x200C, 0x200C), (0x302E, 0x302F), (0xFF9E, 0xFF9F), (0x1133E, 0x1133E), (0x11357, 0x11357),
    (0x114B0, 0x114B0), (0x114BD, 0x114BD), (0x115AF, 0x115AF), (0x11930, 0x11930), (0x1D165, 0x1D165),
    (0x1D16E, 0x1D172), (0xE0020, 0xE007F), (0x1F3FB, 0x1F3FF),
]
SPACING_EXCEPTIONS = [
    (0x102B, 0x102C), (0x1038, 0x1038), (0x1062, 0x1064), (0x1067, 0x106D), (0x1083, 0x1083), (0x1087, 0x108C),
    (0x108F, 0x108F), (0x109A, 0x109C), (0x1A61, 0x1A61), (0x1A63, 0x1A64), (0xAA7B, 0xAA7B), (0xAA7D, 0xAA7D),
    (0x11720, 0x11721),
]
PREPEND_LIST = [
    (0x0600, 0x0605), (0x06DD, 0x06DD), (0x070F, 0x070F), (0x0890, 0x0891), (0x08E2, 0x08E2), (0x0D4E, 0x0D4E),
    (0x110BD, 0x110BD), (0x110CD, 0x110CD), (0x111C2, 0x111C3), (0x1193F, 0x1193F), (0x11941, 0x11941),
    (0x11A3A, 0x11A3A), (0x11A84, 0x11A89), (0x11D46, 0x11D46), (0x11F02, 0x11F02),
]
# Extended_Pictographic, from emoji-data.txt.
PICTOGRAPHIC = [
    (0x00A9, 0x00A9), (0x00AE, 0x00AE), (0x203C, 0x203C), (0x2049, 0x2049), (0x2122, 0x2122), (0x2139, 0x2139),
    (0x2194, 0x2199), (0x21A9, 0x21AA), (0x231A, 0x231B), (0x2328, 0x2328), (0x2388, 0x2388), (0x23CF, 0x23CF),
    (0x23E9, 0x23F3), (0x23F8, 0x23FA), (0x24C2, 0x24C2), (0x25AA, 0x25AB), (0x25B6, 0x25B6), (0x25C0, 0x25C0),
    (0x25FB, 0x25FE), (0x2600, 0x2605), (0x2607, 0x2612), (0x2614, 0x2685), (0x2690, 0x2705), (0x2708, 0x2712),
    (0x2714, 0x2714), (0x2716, 0x2716), (0x271D, 0x271D), (0x2721, 0x2721), (0x2728, 0x2728), (0x2733, 0x2734),
    (0x2744, 0x2744), (0x2747, 0x2747), (0x274C, 0x274C), (0x274E, 0x274E), (0x2753, 0x2755), (0x2757, 0x2757),
    (0x2763, 0x2767), (0x2795, 0x2797), (0x27A1, 0x27A1), (0x27B0, 0x27B0), (0x27BF, 0x27BF), (0x2934, 0x2935),
    (0x2B05, 0x2B07), (0x2B1B, 0x2B1C), (0x2B50, 0x2B50), (0x2B55, 0x2B55), (0x3030, 0x3030), (0x303D, 0x303D),
    (0x3297, 0x3297), (0x3299, 0x3299), (0x1F000, 0x1F0FF), (0x1F10D, 0x1F10F), (0x1F12F, 0x1F12F),
    (0x1F16C, 0x1F171), (0x1F17E, 0x1F17F), (0x1F18E, 0x1F18E), (0x1F191, 0x1F19A), (0x1F1AD, 0x1F1E5),
    (0x1F201, 0x1F20F), (0x1F21A, 0x1F21A), (0x1F22F, 0x1F22F), (0x1F232, 0x1F23A), (0x1F23C, 0x1F23F),
    (0x1F249, 0x1F3FA), (0x1F400, 0x1F53D), (0x1F546, 0x1F64F), (0x1F680, 0x1F6FF), (0x1F774, 0x1F77F),
    (0x1F7D5, 0x1F7FF), (0x1F80C, 0x1F80F), (0x1F848, 0x1F84F), (0x1F85A, 0x1F85F), (0x1F888, 0x1F88F),
    (0x1F8AE, 0x1F8FF), (0x1F90C, 0x1F93A), (0x1F93C, 0x1F945), (0x1F947, 0x1FAFF), (0x1FC00, 0x1FFFD),
]
# Indic_Conjunct_Break (GB9c): the scripts with a virama linker.
LINKERS = {0x094D, 0x09CD, 0x0ACD, 0x0B4D, 0x0C4D, 0x0D4D}
CONJUNCT_BLOCKS = [(0x0900, 0x097F), (0x0980, 0x09FF), (0x0A80, 0x0AFF), (0x0B00, 0x0B7F), (0x0C00, 0x0C7F),
                   (0x0D00, 0x0D7F)]


def within(c, spans):
    return any(a <= c <= b for a, b in spans)


def grapheme_class(c):
    ch = chr(c)
    cat = ud.category(ch)
    if c == 0x0D:
        return CR
    if c == 0x0A:
        return LF
    if c == 0x200D:
        return ZWJ
    if within(c, PREPEND_LIST):
        return PREPEND
    if cat in ("Mn", "Me") or within(c, OTHER_GRAPHEME_EXTEND):
        return EXTEND
    if cat in ("Cc", "Zl", "Zp") or (cat == "Cf" and c not in (0x200C, 0x200D)):
        return CONTROL
    if 0x1F1E6 <= c <= 0x1F1FF:
        return RI
    if (cat == "Mc" and not within(c, SPACING_EXCEPTIONS)) or c in (0x0E33, 0x0EB3):
        return SPACING
    if 0x1100 <= c <= 0x115F or 0xA960 <= c <= 0xA97C:
        return L
    if 0x1160 <= c <= 0x11A7 or 0xD7B0 <= c <= 0xD7C6:
        return V
    if 0x11A8 <= c <= 0x11FF or 0xD7CB <= c <= 0xD7FB:
        return T
    if 0xAC00 <= c <= 0xD7A3:
        return LV if (c - 0xAC00) % 28 == 0 else LVT
    if within(c, PICTOGRAPHIC):
        return PICT
    return OTHER


def conjunct_class(c):
    """0: none, 1: consonant, 2: linker, 3: extend (GB9c)."""
    if c in LINKERS:
        return 2
    ch = chr(c)
    if within(c, CONJUNCT_BLOCKS) and ud.category(ch) == "Lo" and ud.name(ch, "").split(" ")[-2:-1] != ["VOWEL"] \
            and "LETTER" in ud.name(ch, "") and "VOWEL" not in ud.name(ch, ""):
        return 1
    if c == 0x200D or (ud.combining(ch) != 0 and grapheme_class(c) == EXTEND):
        return 3
    return 0


# --- Case ------------------------------------------------------------------

def mapping(f):
    """Single-character changes as runs (start, end, stride, delta), and
    longer ones as (c, text)."""
    single, multi = [], []
    for c in ALL:
        if 0xD800 <= c <= 0xDFFF:
            continue
        m = f(chr(c))
        if m == chr(c):
            continue
        if len(m) == 1:
            single.append((c, ord(m) - c))
        else:
            multi.append((c, m))
    runs = []
    for c, d in single:
        if runs:
            s, e, stride, delta = runs[-1]
            if delta == d and ((stride == 0 and c - e in (1, 2)) or (stride and c - e == stride)):
                runs[-1] = (s, c, c - e if stride == 0 else stride, delta)
                continue
        runs.append((c, c, 0, d))
    return [(s, e, max(stride, 1), d + BIAS) for s, e, stride, d in runs], multi


def is_cased(c):
    ch = chr(c)
    return ud.category(ch) in ("Lu", "Ll", "Lt") or ch.lower() != ch or ch.upper() != ch


def is_case_ignorable(c):
    ch = chr(c)
    return ud.category(ch) in ("Mn", "Me", "Cf", "Lm", "Sk") or c in (0x27, 0x2E, 0x3A, 0x5E, 0x60, 0xA8, 0xAD,
                                                                       0xAF, 0xB4, 0xB7, 0xB8, 0x2018, 0x2019,
                                                                       0x2024, 0x2027)


# --- Normalization ---------------------------------------------------------

def decomposition(c, compat):
    d = ud.decomposition(chr(c))
    if not d or (d.startswith("<") and not compat):
        return None
    parts = [int(x, 16) for x in d.split() if not x.startswith("<")]
    return parts


def full(c, compat):
    d = decomposition(c, compat)
    if d is None:
        return [c]
    out = []
    for x in d:
        out.extend(full(x, compat))
    return out


def main():
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../..")
    out = []
    w = out.append
    w("// Copyright (c) 2026 Nassim MOUALEK")
    w("// SPDX-License-Identifier: MIT OR Apache-2.0")
    w("")
    w(f"// Generated by tools/unicode/gen.py from Unicode {ud.unidata_version}: do not edit.")
    w("// Each table is a run of fixed-width entries; a number is four characters")
    w("// in base 52 from `(` (see `__ucdNumber`).")
    w("")
    w("// The version of Unicode these tables follow.")
    w(f'pub fun unicodeVersion(): String = "{ud.unidata_version}"')
    w("")

    def table(name, rows, comment):
        w(f"// {comment}")
        w(f'fun {name}(): String = "{entries(rows)}"')
        w("")

    g = ranges(grapheme_class)
    table("__ucdGrapheme", g, f"Grapheme_Cluster_Break and Extended_Pictographic: (start, class), {len(g)} runs.")
    k = ranges(conjunct_class)
    table("__ucdConjunct", k, f"Indic_Conjunct_Break: (start, 0 none, 1 consonant, 2 linker, 3 extend), {len(k)} runs.")
    cc = ranges(lambda c: ud.combining(chr(c)))
    table("__ucdCombining", cc, f"Canonical_Combining_Class: (start, class), {len(cc)} runs.")
    gc = ranges(lambda c: CATEGORIES.index(ud.category(chr(c))))
    table("__ucdCategory", gc, f"General_Category: (start, index in {' '.join(CATEGORIES)}), {len(gc)} runs.")
    cs = ranges(lambda c: (1 if is_cased(c) else 0) + (2 if is_case_ignorable(c) else 0))
    table("__ucdCased", cs, f"Cased (1) and Case_Ignorable (2), for the final sigma: (start, bits), {len(cs)} runs.")

    pool = []

    def pooled(cps):
        at = len(pool)
        pool.extend(cps)
        return at

    for name, f, what in [("Upper", str.upper, "upper case"), ("Lower", str.lower, "lower case"),
                          ("Fold", str.casefold, "case folding")]:
        single, multi = mapping(f)
        table(f"__ucd{name}", single, f"Full {what}, one character to one: (start, end, stride, delta + {BIAS}).")
        rows = [(c, pooled([ord(x) for x in m]), len(m)) for c, m in multi]
        table(f"__ucd{name}Long", rows, f"Full {what} to several characters: (char, start in the pool, count).")

    for name, compat in [("Canonical", False), ("Compatible", True)]:
        rows = []
        for c in ALL:
            if 0xAC00 <= c <= 0xD7A3:
                continue
            if decomposition(c, compat) is None:
                continue
            if compat and decomposition(c, False) is not None and full(c, True) == full(c, False):
                continue
            d = full(c, compat)
            rows.append((c, pooled(d), len(d)))
        table(f"__ucd{name}", rows, f"Full {name.lower()} decompositions, Hangul aside: (char, start in the pool, count).")

    pairs = []
    for c in ALL:
        d = decomposition(c, False)
        if d is None or len(d) != 2:
            continue
        if ud.normalize("NFC", chr(c)) != chr(c):
            continue
        pairs.append((d[0], d[1], c))
    pairs.sort()
    table("__ucdCompose", pairs, f"Primary composites: (first, second, composed), sorted, {len(pairs)} pairs.")
    table("__ucdPool", [(x,) for x in pool], f"Characters the mappings above point to, {len(pool)} of them.")

    path = os.path.join(root, "src/compiler-rs/dovy_hir/src/unicode.dovy")
    with open(path, "w") as f:
        f.write("\n".join(out))
    print(f"wrote {path}: {os.path.getsize(path)} bytes", file=sys.stderr)


if __name__ == "__main__":
    main()
