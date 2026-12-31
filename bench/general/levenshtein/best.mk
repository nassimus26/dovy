// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Mk at its best: the two rows, each filled in two passes.
// The first takes what comes from the row above, the second what comes from
// the left, both eight cells at a time.
import std.simd

// No word is longer than 64 letters; a row has room for whole vectors.
const Room = 80

type V = simd.Vec[i32, 8]

Distance(a: []u8, b: []u8): int {
    s := if a.Len() <= b.Len() { a } else { b }
    t := if a.Len() <= b.Len() { b } else { a }
    m := s.Len()
    var letters: [Room]i32 = [0; Room]
    var above: [Room]i32 = [0; Room]
    var below: [Room]i32 = [0; Room]
    for j in 0..m {
        letters[j] = i32(s[j])
    }
    for j in 0..m + 1 {
        above[j] = Cast[i32](j)
    }
    var prev := mut above[..]
    var curr := mut below[..]
    one := V.Splat(1)
    two := V.Splat(2)
    four := V.Splat(4)
    steps := V.FromArray([1, 2, 3, 4, 5, 6, 7, 8])
    for i in 0..t.Len() {
        c := V.Splat(i32(t[i]))
        var j := 0
        for j < m {
            diagonal := V.FromSlice(prev[..], j)
            same := V.FromSlice(letters[..], j) == c
            changed := same.Select(diagonal, diagonal +% one)
            (V.FromSlice(prev[..], j + 1) +% one).Min(changed).CopyTo(curr, j + 1)
            j += 8
        }
        // What comes from the left: the smallest so far, plus one for each
        // step from it, by steps of one, two and four, then from the eight
        // cells before.
        curr[0] = Cast[i32](i + 1)
        var left := V.Splat(curr[0])
        j = 1
        for j <= m {
            var x := V.FromSlice(curr[..], j)
            x = x.Min(x.Shuffle(x, [0, 0, 1, 2, 3, 4, 5, 6]) +% one)
            x = x.Min(x.Shuffle(x, [0, 0, 0, 1, 2, 3, 4, 5]) +% two)
            x = x.Min(x.Shuffle(x, [0, 0, 0, 0, 0, 1, 2, 3]) +% four)
            x = x.Min(left +% steps)
            x.CopyTo(curr, j)
            left = x.Broadcast(7)
            j += 8
        }
        tmp := prev
        prev = curr
        curr = tmp
    }
    return int(prev[m])
}

export Main(sys: &System): OutOfMemory|WriteError!void {
    var size := 60
    if sys.args.Len() > 1 {
        size = int(sys.args[1].ParseInt() else { 60 })
    }
    letters := b"abcd"
    var bytes := List[u8].New(sys.arena)
    var starts := List[int].New(sys.arena)
    var lens := List[int].New(sys.arena)
    var x := 1
    for _ in 0..size {
        x = x * 48271 % 2147483647
        len := 8 + x % 57
        try starts.Push(bytes.Len())
        try lens.Push(len)
        for _ in 0..len {
            x = x * 48271 % 2147483647
            try bytes.Push(letters[x % 4])
        }
    }
    var sum := 0
    var pairs := 0
    for i in 0..size {
        for j in i + 1..size {
            a := bytes[starts[i]..starts[i] + lens[i]]
            b := bytes[starts[j]..starts[j] + lens[j]]
            sum += Distance(a, b)
            pairs += 1
        }
    }
    try sys.Print("{pairs} {sum}\n", (pairs, sum))
}
