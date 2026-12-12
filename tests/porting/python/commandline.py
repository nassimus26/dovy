# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# argparse: positional arguments with the rest into a list, flags, short
# options, typed options with defaults, choices, a repeated option
# appended to a list, an optional number, and wrong arguments refused.

import argparse


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise ValueError(message)


def parser():
    p = Parser(prog="copy", description="Copies files.")
    p.add_argument("source", help="where to copy from")
    p.add_argument("dest")
    p.add_argument("more", nargs="*")
    p.add_argument("-v", "--verbose", action="store_true", help="says more")
    p.add_argument("-n", "--level", type=int, default=3)
    p.add_argument("--max-size", type=int, default=100)
    p.add_argument("--mode", choices=["fast", "very-safe"], default="fast")
    p.add_argument("--tag", action="append", default=[])
    p.add_argument("--ratio", type=float, default=None)
    p.add_argument("--owner", required=True)
    return p


def show(args):
    try:
        a = parser().parse_args(args)
    except ValueError:
        print("refused:", " ".join(args))
        return
    print(f"{a.source} -> {a.dest} {a.more} verbose={a.verbose} level={a.level} "
          f"max={a.max_size} mode={a.mode} tags={a.tag} ratio={a.ratio} owner={a.owner}")


show(["a", "b", "--owner", "me"])
show(["-v", "--level=7", "a", "--max-size", "5", "b", "c", "d", "--owner=ann", "--tag", "x", "--tag", "y"])
show(["--mode", "very-safe", "--ratio", "0.5", "-n", "9", "--owner", "o", "src", "dst"])
show(["a", "--owner", "me"])
show(["a", "b"])
show(["a", "b", "--owner", "me", "--level", "x"])
show(["a", "b", "--owner", "me", "--colour"])
show(["a", "b", "--owner", "me", "--mode", "slow"])
