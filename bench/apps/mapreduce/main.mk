// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in Mk, written as main.dovy is: SIZE numbers split into four
// equal ranges, one task each (Mk runs tasks on one carrier thread per
// core). A worker tests each of its numbers for primality by trial
// division and counts the primes per bucket in a Map of its own, in an
// arena of its own, then hands its counts back in its own piece of a
// shared slice; the main task merges them into one Map.

const WORKERS = 4
const BUCKETS = 5000

IsPrime(v: int): bool {
    if v < 2 {
        return false
    }
    if v % 2 == 0 {
        return v == 2
    }
    var d := 3
    for d * d <= v {
        if v % d == 0 {
            return false
        }
        d += 2
    }
    return true
}

Work(heap: &Heap, lo: int, hi: int, out: mut []int) {
    var scratch := Arena.New(heap) else {
        return
    }
    defer scratch.Free()
    var counts := Map[int, int].New(&scratch)
    for i in lo..hi {
        x := (i + 1) * 2654435761 % 4294967291
        if IsPrime(x % 100000000) {
            n := counts.Ensure(x % BUCKETS, 0) else {
                return
            }
            *n += 1
        }
    }
    for (key, value) in counts.Iter() {
        out[*key] = *value
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var parts := try a.Slice[int](WORKERS * BUCKETS)
    scope s := sys.io.Scope() {
        var w := 0
        for piece in parts.ChunksMut(BUCKETS) {
            s.go Work(sys.heap, w * size / WORKERS, (w + 1) * size / WORKERS, piece)
            w += 1
        }
    }
    var merged := Map[int, int].New(a)
    for w in 0..WORKERS {
        for key in 0..BUCKETS {
            c := parts[w * BUCKETS + key]
            if c > 0 {
                n := try merged.Ensure(key, 0)
                *n += c
            }
        }
    }
    var primes := 0
    var best := 0
    var keys := List[int].New(a)
    for (key, value) in merged.Iter() {
        primes += *value
        if *value > best {
            best = *value
        }
        try keys.Push(*key)
    }
    keys.Sort(fn(x: &int, y: &int): bool { return *x < *y })
    var check := 0
    for key in keys.Items() {
        check = (check * 31 + key * *merged.Get(&key).Must()) % 1000000007
    }
    try sys.Print("{n} {primes} {best} {check}\n", (n: merged.Len(), primes, best, check))
}
