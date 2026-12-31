// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in Mk at its best: four inner cells of a row at a time.
import std.simd

type V = simd.Vec[f64, 4]

// The inner cells of one row, from the row above, the row itself and the row
// below.
Inner(out: mut []f64, up: []f64, mid: []f64, down: []f64) {
    n := out.Len()
    fifth := V.Splat(0.2)
    var j := 1
    for j + 4 <= n - 1 {
        sides := V.FromSlice(mid, j - 1) + V.FromSlice(mid, j + 1)
        cells := V.FromSlice(up, j) + V.FromSlice(down, j) + sides + V.FromSlice(mid, j)
        (cells * fifth).CopyTo(out, j)
        j += 4
    }
    for j < n - 1 {
        out[j] = (up[j] + down[j] + mid[j - 1] + mid[j + 1] + mid[j]) * 0.2
        j += 1
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 20 }
    var grid := List[List[f64]].New(sys.arena)
    var next := List[List[f64]].New(sys.arena)
    for i in 0..n {
        var row := List[f64].New(sys.arena)
        try row.Resize(n, 0.0)
        for j in 0..n {
            row[j] = Cast[f64]((i * 31 + j * 17) % 10)
        }
        try grid.Push(row)
        var zero := List[f64].New(sys.arena)
        try zero.Resize(n, 0.0)
        try next.Push(zero)
    }
    for _ in 0..20 {
        for i in 1..n - 1 {
            Inner(mut next[i][..], grid[i - 1][..], grid[i][..], grid[i + 1][..])
        }
        Swap(mut grid, mut next)
    }
    var sum := 0.0
    for i in 0..n {
        for j in 0..n {
            sum += grid[i][j]
        }
    }
    try sys.Print("{sum}\n{c}\n", (sum, c: grid[n / 2][n / 2]))
}
