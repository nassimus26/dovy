// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Go, written as main.dovy is.

package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

func distance(a, b string) int {
	s, t := a, b
	if len(a) > len(b) {
		s, t = b, a
	}
	m, n := len(s), len(t)
	prev := make([]int, m+1)
	curr := make([]int, m+1)
	for j := 0; j <= m; j++ {
		prev[j] = j
	}
	for i := 1; i <= n; i++ {
		curr[0] = i
		c := t[i-1]
		for j := 1; j <= m; j++ {
			cost := 1
			if s[j-1] == c {
				cost = 0
			}
			curr[j] = min(prev[j]+1, curr[j-1]+1, prev[j-1]+cost)
		}
		prev, curr = curr, prev
	}
	return prev[m]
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
	sum, pairs := 0, 0
	for i := range words {
		for j := i + 1; j < len(words); j++ {
			sum += distance(words[i], words[j])
			pairs++
		}
	}
	fmt.Println(pairs, sum)
}
