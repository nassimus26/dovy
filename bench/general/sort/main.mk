// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Sort in Mk: records by score with the library's stable sort, then the
// numbers with its unstable one, each with a comparison literal.

struct Record {
    id: int
    score: int
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    var records := try List[Record].WithCapacity(sys.arena, size)
    var numbers := try List[int].WithCapacity(sys.arena, size)
    var x := 1
    for i in 0..size {
        x = x * 48271 % 2147483647
        try records.Push(Record(id: i, score: x % 1000))
        try numbers.Push(x)
    }
    try records.SortStable(sys.heap.Alloc(), fn(a: &Record, b: &Record): bool { return a.score < b.score })
    var check := 0
    for r in &records {
        check = (check * 31 + r.id) % 1000000007
    }
    numbers.Sort(fn(a: &int, b: &int): bool { return *a < *b })
    try sys.Print("{check} {a} {b} {c}\n", (check, a: numbers[0], b: numbers[size / 2], c: numbers[size - 1]))
}
