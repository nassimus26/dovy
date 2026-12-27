# 7. Short versions

## Intro

Operators, comparisons, ranges, indexing and text formatting, and the order in which they are computed.

## 7.8

{example}

`1..5` includes 5 and `0..<n` stops before `n`. Leave a side out for an open range: `2..`, `..<0`. Ranges work in loops, slices and patterns.

## 7.9

`x in c` works on ranges, lists, sets, the keys of a map and text: `"at" in "cat"`. A type of yours gets it by having a `contains(x): Bool` method.

## 7.10

{example}

A range as the index gives a part of a list, of `Bytes` or of a string. An index outside the collection fails. A type of yours can be sliced once it has a `slice` method.

## 7.13

{example}

An assignment gives no value: `a = b = c` does not compile. To count words in a map, say what a missing word counts as: `counts[word] = (counts[word] ?? 0) + 1`.

## 7.14

Put a value in a text with `"$name"` or `"${expr}"`. After a `:`, say how to format it:

{table}
