// levenshtein in Mk, written as main.dovy is.
import std.math

Distance(al: &Alloc, a: []u8, b: []u8): OutOfMemory!int {
    s := if a.Len() <= b.Len() { a } else { b }
    t := if a.Len() <= b.Len() { b } else { a }
    m := s.Len()
    n := t.Len()
    var prev := HeapList[int].New(al)
    defer prev.Free(al)
    var curr := HeapList[int].New(al)
    defer curr.Free(al)
    for j in 0..m + 1 {
        try prev.Push(al, j)
        try curr.Push(al, 0)
    }
    for i in 1..n + 1 {
        curr[0] = i
        c := t[i - 1]
        for j in 1..m + 1 {
            cost := if s[j - 1] == c { 0 } else { 1 }
            curr[j] = math.Min(math.Min(prev[j] + 1, curr[j - 1] + 1), prev[j - 1] + cost)
        }
        tmp := prev
        prev = curr
        curr = tmp
    }
    return prev[m]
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
    al := sys.heap.Alloc()
    var sum := 0
    var pairs := 0
    for i in 0..size {
        for j in i + 1..size {
            a := bytes[starts[i]..starts[i] + lens[i]]
            b := bytes[starts[j]..starts[j] + lens[j]]
            sum += try Distance(al, a, b)
            pairs += 1
        }
    }
    try sys.Print("{pairs} {sum}\n", (pairs, sum))
}
