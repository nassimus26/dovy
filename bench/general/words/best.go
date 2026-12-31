// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in Go at its best: the text in one slice of bytes, every word a
// string that shares it, the counts behind pointers so that a word is
// looked for once, and the upper-case copies written over one buffer.
package main

import (
	"bytes"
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
	counts := map[string]*int{}
	for _, w := range words {
		if n := counts[w]; n != nil {
			*n++
		} else {
			first := 1
			counts[w] = &first
		}
	}
	best, once := 0, 0
	for word, p := range counts {
		n := *p
		if n > best {
			best = n
		}
		if n == 1 {
			once += len(word)
		}
	}
	upper := 0
	prefix := []byte("KA")
	var buffer []byte
	for _, w := range words {
		buffer = append(buffer[:0], w...)
		for i, c := range buffer {
			if 'a' <= c && c <= 'z' {
				buffer[i] = c - 32
			}
		}
		if bytes.HasPrefix(buffer, prefix) {
			upper++
		}
	}
	fmt.Println(len(words), len(counts), best, once, upper)
}
