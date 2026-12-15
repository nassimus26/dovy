// binary-trees in Mk, written as reference.c is: each node on the heap,
// in a Box, freed when its tree is released.

struct Node {
    left: ?Box[Node]
    right: ?Box[Node]
}

// Out of memory is a panic here, as it is in the other languages.
Make(a: &Alloc, depth: int): Box[Node] {
    if depth == 0 {
        return Box[Node].New(a, Node(left: none, right: none)).Must()
    }
    l := Make(a, depth - 1)
    r := Make(a, depth - 1)
    return Box[Node].New(a, Node(left: some(l), right: some(r))).Must()
}

Check(n: &Node): i64 {
    var c: i64 = 1
    if l := &n.left {
        c += Check(l.Ref())
    }
    if r := &n.right {
        c += Check(r.Ref())
    }
    return c
}

Release(a: &Alloc, b: Box[Node]) {
    Node(left, right) := b.Take(a)
    if l := left {
        Release(a, l)
    }
    if r := right {
        Release(a, r)
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    a := sys.heap.Alloc()
    var max_depth := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 10 }
    if max_depth < 6 {
        max_depth = 6
    }
    stretch := Make(a, max_depth + 1)
    stretch_check := Check(stretch.Ref())
    Release(a, stretch)
    try sys.Print("stretch tree of depth {d}\t check: {stretch_check}\n", (d: max_depth + 1, stretch_check))
    long_lived := Make(a, max_depth)
    defer Release(a, long_lived)
    var depth := 4
    for depth <= max_depth {
        iterations := 1 << (max_depth - depth + 4)
        var total: i64 = 0
        for _ in 0..iterations {
            t := Make(a, depth)
            total += Check(t.Ref())
            Release(a, t)
        }
        try sys.Print("{iterations}\t trees of depth {depth}\t check: {total}\n", (iterations, depth, total))
        depth += 2
    }
    try sys.Print("long lived tree of depth {max_depth}\t check: {c}\n", (max_depth, c: Check(long_lived.Ref())))
}
