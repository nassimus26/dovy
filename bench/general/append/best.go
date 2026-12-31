// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Go at its best: the pieces written to one buffer in place, and
// the sevens counted by the library's vectorized count.
package main

import (
	"bytes"
	"fmt"
	"os"
	"strconv"
)

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	var text bytes.Buffer
	for i := range size {
		piece := append(text.AvailableBuffer(), 'x')
		piece = strconv.AppendInt(piece, int64(i), 10)
		text.Write(append(piece, ','))
	}
	fmt.Println(text.Len(), bytes.Count(text.Bytes(), []byte{'7'}))
}
