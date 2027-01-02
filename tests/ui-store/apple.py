#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Stands in for the tools of a Mac that products/ui/shell-ios/device.sh calls, for
# src/compiler-rs/dovy_cli/tests/ui_store.rs: it is linked under each one's name,
# notes how it was called in $CALLS, and does the part of the work that the
# script or the test reads.
import os
import plistlib
import sys

name, args = os.path.basename(sys.argv[0]), sys.argv[1:]
with open(os.environ["CALLS"], "a") as f:
    f.write(" ".join([name] + args).replace("\n", " ") + "\n")


def at(d, path):
    for p in [p for p in path.split(":") if p]:
        d = d[int(p)] if isinstance(d, list) else d[p]
    return d


if name == "uname":
    print("Darwin")
elif name == "sw_vers":
    print("25C56")
elif name == "xcodebuild":
    print("Xcode 27.2\nBuild version 27C52")
elif name == "security" and args[0] == "cms":
    sys.stdout.write(open(args[args.index("-i") + 1]).read())
elif name == "security":
    print('  1) AAAA1111 "Apple Development: A Person (PERSON1234)"')
    print('  2) BBBB2222 "Apple Distribution: A Team (ABCDE12345)"')
elif name == "PlistBuddy":
    out = "-x" in args
    command, file = args[args.index("-c") + 1], args[-1]
    d = plistlib.load(open(file, "rb"))
    verb, _, rest = command.partition(" ")
    if verb == "Print":
        try:
            v = at(d, rest)
        except (KeyError, IndexError):
            sys.exit(1)
        sys.stdout.write(plistlib.dumps(v).decode() if out else f"{v}\n")
        sys.exit(0)
    if verb == "Merge":
        d.update(plistlib.load(open(rest, "rb")))
    elif verb == "Set":
        path, _, v = rest.partition(" ")
        d[path.strip(":")] = v
    elif verb == "Add":
        path, kind, *v = rest.split(" ", 2)
        parts = [p for p in path.split(":") if p]
        if len(parts) == 2:
            d[parts[0]].append(v[0])
        else:
            d[parts[0]] = [] if kind == "array" else v[0]
    plistlib.dump(d, open(file, "wb"))
elif name == "xcrun" and "--show-sdk-version" in args:
    print("27.2")
elif name == "xcrun" and "--show-sdk-build-version" in args:
    print("24C54")
elif name == "xcrun" and args[0] == "actool":
    plistlib.dump({"CFBundleIcons": {"CFBundlePrimaryIcon": {"CFBundleIconName": "AppIcon"}}},
                  open(args[args.index("--output-partial-info-plist") + 1], "wb"))
elif name == "xcrun" and args[:3] == ["devicectl", "list", "devices"]:
    print("My iPhone   my-iphone.local   D0C2A7B1-3F5E-4A6B-9C8D-0123456789AB   available (paired)   iPhone 17")
elif name == "xcrun" and "--console" in args:
    # A phone's console ends its lines with a carriage return as well.
    print("dovy-ui-test: renderer metal, 40 frames, 41 beats", end="\r\n")
    print(f"dovy-ui-test: against the reference rasterizer: 12 pixels differ, by at most {os.environ.get('LEVELS', '1')}", end="\r\n")
    print(f"dovy-ui-test: {os.environ.get('VERDICT', 'passed')}", end="\r\n")
elif name == "dovy":
    # `dovy build --target ios-arm64 [--release]` in the project.
    kind = "release" if "--release" in args else "dev"
    where = os.path.join("target", "ios-arm64", kind)
    os.makedirs(where, exist_ok=True)
    program = next(l.split('"')[1] for l in open("dovy.toml") if l.startswith("name"))
    with open(os.path.join(where, program), "w") as f:
        f.write("a program\n")
    os.chmod(os.path.join(where, program), 0o755)
