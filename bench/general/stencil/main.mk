// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A five-point stencil in Mk, written as reference.c is: rows of their
// own, two grids swapped after each step.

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
            up := &grid[i - 1]
            mid := &grid[i]
            down := &grid[i + 1]
            out := mut next[i]
            for j in 1..n - 1 {
                out[j] = (up[j] + down[j] + mid[j - 1] + mid[j + 1] + mid[j]) * 0.2
            }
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
