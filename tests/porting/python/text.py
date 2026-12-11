# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# String methods whose rules differ from Dovy's: positions in characters
# and -1 when missing, counting, partition, rsplit, strip with characters,
# zfill with a sign, title, isdigit and splitlines.

text = "Dovy compiles ahead of time.\r\nPython runs a VM.\n\nBoth are fun."
lines = text.splitlines()
print(len(lines), [line for line in lines if line])
print(text.count("o"), text.find("ahead"), text.find("zzz"), "ünïcode ü".rfind("ü"))
print(text.replace("fun", "useful").splitlines()[-1])
head, sep, tail = "key=value=more".partition("=")
print(head, sep, tail, "key=value=more".rpartition("=")[2], "none".partition("=") == ("none", "", ""))
print("a-b-c".rsplit("-", 1), "a-b-c".rsplit("-"))
print("42".isdigit(), "4a".isdigit(), "".isdigit())
print("x".zfill(3), "7".zfill(3), "-7".zfill(4), "12345".zfill(3))
print("--trim--".strip("-"), "xxhixx".lstrip("x"), "xxhixx".rstrip("x"), "  pad  ".strip())
print("hello world".title(), "it's o'neil 3rd".title(), "Ünïcode".upper())
