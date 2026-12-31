// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Go at its best: the two rows, each filled in two passes.
// The first takes what comes from the row above, the second what comes from
// the left, both eight cells at a time.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
	"strings"
)

// No word is longer than 64 letters; a row has room for whole vectors.
type row [80]int32

func distance(a, b string, letters *[80]int32) int {
	s, t := a, b
	if len(a) > len(b) {
		s, t = b, a
	}
	m := len(s)
	var rows [2]row
	prev, curr := &rows[0], &rows[1]
	for j := range m {
		letters[j] = int32(s[j])
	}
	for j := range m + 1 {
		prev[j] = int32(j)
	}
	one, two, four := BroadcastInt32x8(1), BroadcastInt32x8(2), BroadcastInt32x8(4)
	steps := LoadInt32x8([]int32{1, 2, 3, 4, 5, 6, 7, 8})
	by1 := LoadUint32x8([]uint32{0, 0, 1, 2, 3, 4, 5, 6})
	by2 := LoadUint32x8([]uint32{0, 0, 0, 1, 2, 3, 4, 5})
	by4 := LoadUint32x8([]uint32{0, 0, 0, 0, 0, 1, 2, 3})
	last := BroadcastUint32x8(7)
	for i := range len(t) {
		c := BroadcastInt32x8(int32(t[i]))
		for j := 0; j < m; j += 8 {
			up, diagonal := LoadInt32x8(prev[j+1:]), LoadInt32x8(prev[j:])
			// A mask read as numbers is -1 where the letters are the same.
			same := LoadInt32x8(letters[j:]).Equal(c).ToInt32x8()
			up.Min(diagonal.Add(same)).Add(one).Store(curr[j+1:])
		}
		// What comes from the left: the smallest so far, plus one for each
		// step from it, by steps of one, two and four, then from the eight
		// cells before.
		curr[0] = int32(i + 1)
		left := BroadcastInt32x8(curr[0])
		for j := 1; j <= m; j += 8 {
			x := LoadInt32x8(curr[j:])
			x = x.Min(x.Permute(by1).Add(one))
			x = x.Min(x.Permute(by2).Add(two))
			x = x.Min(x.Permute(by4).Add(four))
			x = x.Min(left.Add(steps))
			x.Store(curr[j:])
			left = x.Permute(last)
		}
		prev, curr = curr, prev
	}
	return int(prev[m])
}

func main() {
	size := 60
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	letters := []string{"a", "b", "c", "d"}
	words := []string{}
	x := 1
	for k := 0; k < size; k++ {
		x = x * 48271 % 2147483647
		n := 8 + x%57
		var w strings.Builder
		for q := 0; q < n; q++ {
			x = x * 48271 % 2147483647
			w.WriteString(letters[x%4])
		}
		words = append(words, w.String())
	}
	var row [80]int32
	sum, pairs := 0, 0
	for i := range words {
		for j := i + 1; j < len(words); j++ {
			sum += distance(words[i], words[j], &row)
			pairs++
		}
	}
	fmt.Println(pairs, sum)
}
