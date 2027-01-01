#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Checks an Android App Bundle (.aab) or APK that apk.sh or Gradle made for
a Dovy-UI application, offline, without Google's tools:

- the layout: a bundle's BundleConfig.pb and base module (manifest/,
  dex/, lib/<abi>/), an APK's AndroidManifest.xml, classes.dex and lib/<abi>/;
- for each ABI asked for, the application's library and the shell's JNI
  glue (libdovyjni.so), each an ELF file for that ABI's machine whose load
  segments are aligned to 16 KiB pages, as Google Play asks of apps for
  Android 15 and later;
- in an APK, each library stored uncompressed is aligned to 16 KiB in the
  file (zipalign -P 16), so it can be mapped from the APK;
- the signature unless --unsigned: a bundle's JAR signature
  (META-INF/*.SF and its block, jarsigner), an APK's signing block (APK
  Signature Scheme v2 or later, apksigner).

    aab-check.py [--unsigned] app.aab [abi ...]

Exits 1 and says what is wrong; prints a line per library when all is right.
"""

import struct
import sys
import zipfile

MACHINES = {"arm64-v8a": 0xB7, "x86_64": 0x3E, "armeabi-v7a": 0x28, "x86": 0x03}
PAGE = 16384


def elf_problems(name, data, abi):
    """What is wrong with the ELF file `data` for `abi` (empty when nothing)."""
    if data[:4] != b"\x7fELF":
        return [f"{name} is not an ELF file"]
    if data[4] != 2 or data[5] != 1:
        return [f"{name} is not a 64-bit little-endian ELF file"]
    machine = struct.unpack_from("<H", data, 18)[0]
    problems = []
    want = MACHINES.get(abi)
    if want is not None and machine != want:
        problems.append(f"{name} is for machine {machine:#x}, not {abi} ({want:#x})")
    phoff = struct.unpack_from("<Q", data, 32)[0]
    phentsize, phnum = struct.unpack_from("<HH", data, 54)
    loads = 0
    for i in range(phnum):
        at = phoff + i * phentsize
        if at + 56 > len(data):
            problems.append(f"{name}: its program headers run past the file")
            break
        kind = struct.unpack_from("<I", data, at)[0]
        align = struct.unpack_from("<Q", data, at + 48)[0]
        if kind == 1:
            loads += 1
            if align < PAGE:
                problems.append(f"{name}: a load segment is aligned to {align} bytes, not 16 KiB (link with -z max-page-size=16384)")
    if loads == 0:
        problems.append(f"{name} has no load segment")
    return problems


def check(path, abis, signed=True):
    """The problems of the bundle or APK at `path`, and a line per library checked."""
    problems, notes = [], []
    try:
        z = zipfile.ZipFile(path)
    except (OSError, zipfile.BadZipFile) as e:
        return [f"{path} is not a zip file: {e}"], notes
    names = set(z.namelist())
    bundle = "BundleConfig.pb" in names
    prefix = "base/" if bundle else ""
    needed = ["BundleConfig.pb", "base/manifest/AndroidManifest.xml", "base/dex/classes.dex"] if bundle else [
        "AndroidManifest.xml", "classes.dex"]
    for n in needed:
        if n not in names:
            problems.append(f"{path} has no {n}")
    if bundle and not any(n.startswith("base/resources.pb") for n in names):
        problems.append(f"{path} has no base/resources.pb (aapt2 link --proto-format)")
    for abi in abis:
        libs = sorted(n for n in names if n.startswith(f"{prefix}lib/{abi}/") and n.endswith(".so"))
        if f"{prefix}lib/{abi}/libdovyjni.so" not in libs:
            problems.append(f"{path} has no {prefix}lib/{abi}/libdovyjni.so (the shell's JNI glue)")
        if not [n for n in libs if not n.endswith("/libdovyjni.so") and not n.endswith("_kt.so")]:
            problems.append(f"{path} has no application library in {prefix}lib/{abi}/")
        for n in libs:
            info = z.getinfo(n)
            problems += elf_problems(n, z.read(n), abi)
            if not bundle and info.compress_type == zipfile.ZIP_STORED:
                # The data starts after the local header: 30 bytes, the name, the extra field.
                with open(path, "rb") as f:
                    f.seek(info.header_offset + 26)
                    name_len, extra_len = struct.unpack("<HH", f.read(4))
                start = info.header_offset + 30 + name_len + extra_len
                if start % PAGE:
                    problems.append(f"{n} is stored at offset {start}, not on a 16 KiB boundary (zipalign -P 16)")
            notes.append(f"{n}: {info.file_size} bytes, ok")
    others = sorted({n.split("/")[1 if not bundle else 2] for n in names if n.startswith(f"{prefix}lib/") and n.count("/") >= (2 if bundle else 1) + 1})
    for abi in others:
        if abi not in abis and abis:
            notes.append(f"{prefix}lib/{abi}/ is there too")
    if signed and bundle:
        meta = [n for n in names if n.startswith("META-INF/")]
        if "META-INF/MANIFEST.MF" not in names or not any(n.endswith(".SF") for n in meta) or not any(
                n.endswith((".RSA", ".EC", ".DSA")) for n in meta):
            problems.append(f"{path} has no JAR signature (META-INF/*.SF and its block): sign it with jarsigner")
    elif signed:
        with open(path, "rb") as f:
            if b"APK Sig Block 42" not in f.read():
                problems.append(f"{path} has no APK signing block: sign it with apksigner")
    return problems, notes


def main(argv):
    signed = "--unsigned" not in argv
    args = [a for a in argv if a != "--unsigned"]
    if not args:
        print(__doc__)
        return 2
    problems, notes = check(args[0], args[1:] or ["arm64-v8a", "x86_64"], signed)
    for n in notes:
        print(n)
    for p in problems:
        print("aab-check: " + p, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
