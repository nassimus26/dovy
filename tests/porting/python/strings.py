# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Splitting, joining, membership, padding and repr of strings.

line = "  name = Ada Lovelace ; born=1815  "
key, value = line.split(";")[0].split("=")
print(repr(key.strip()), repr(value.strip()))
words = "the quick  brown\tfox".split()
print(len(words), "-".join(words))
print("fox" in words, "quick" in "the quick fox", "the quick".startswith("the"))
print(" ".join(w[0].upper() + w[1:] for w in words))
print("a,b,,c".split(","))
print("x".join(["1", "2", "3"]), "ab" * 3)
print(f"{'left':<8}|{'right':>8}|")
print(repr("it's"), repr('say "hi"'))
