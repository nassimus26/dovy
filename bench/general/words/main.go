// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in Go, written as main.dovy is, with strings.Builder and a map.
package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	syllables := []string{"ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"}
	var text strings.Builder
	x := int64(1)
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		parts := 1 + x%3
		y := x
		for k := int64(0); k < parts; k++ {
			text.WriteString(syllables[y%12])
			y /= 12
		}
		text.WriteString(" ")
	}
	words := strings.Split(strings.TrimSpace(text.String()), " ")
	counts := map[string]int{}
	for _, w := range words {
		counts[w]++
	}
	best, once := 0, 0
	for word, n := range counts {
		if n > best {
			best = n
		}
		if n == 1 {
			once += len(word)
		}
	}
	upper := 0
	for _, w := range words {
		if strings.HasPrefix(strings.ToUpper(w), "KA") {
			upper++
		}
	}
	fmt.Println(len(words), len(counts), best, once, upper)
}
