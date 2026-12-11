// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Go, written as main.dovy is, with a strings.Builder: `+=` on
// a Go string copies the whole text each time, and Go programs do not
// grow a text that way.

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
	var b strings.Builder
	for i := 0; i < size; i++ {
		b.WriteString("x" + strconv.Itoa(i) + ",")
	}
	text := b.String()
	sevens := 0
	for _, c := range text {
		if c == '7' {
			sevens++
		}
	}
	fmt.Println(len(text), sevens)
}
