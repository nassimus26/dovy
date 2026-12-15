// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fannkuch-redux in Mk, written as reference.c is.

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 7 }
    var perm := List[int].New(sys.arena)
    try perm.Resize(n, 0)
    var perm1 := List[int].New(sys.arena)
    try perm1.Resize(n + 1, 0)
    var count := List[int].New(sys.arena)
    try count.Resize(n + 1, 0)
    for i in 0..n {
        perm1[i] = i
    }
    var max_flips := 0
    var checksum := 0
    var perm_count := 0
    var r := n
    for {
        for r != 1 {
            count[r - 1] = r
            r -= 1
        }
        for i in 0..n {
            perm[i] = perm1[i]
        }
        var flips := 0
        for perm[0] != 0 {
            k := perm[0]
            var lo := 0
            var hi := k
            for lo < hi {
                t := perm[lo]
                perm[lo] = perm[hi]
                perm[hi] = t
                lo += 1
                hi -= 1
            }
            flips += 1
        }
        if flips > max_flips {
            max_flips = flips
        }
        checksum += if perm_count % 2 == 0 { flips } else { -flips }
        for {
            if r == n {
                try sys.Print("{checksum} {max_flips}\n", (checksum, max_flips))
                return
            }
            first := perm1[0]
            for i in 0..r {
                perm1[i] = perm1[i + 1]
            }
            perm1[r] = first
            count[r] -= 1
            if count[r] > 0 {
                break
            }
            r += 1
        }
        perm_count += 1
    }
}
