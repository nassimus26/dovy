// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in Go at its best: every line written over one buffer, and the
// field read where it is.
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
	total, count := 0, 0
	line := make([]byte, 0, 64)
	for i := range size {
		line = append(line[:0], "item-"...)
		line = strconv.AppendInt(line, int64(i), 10)
		line = append(line, ':')
		line = strconv.AppendInt(line, int64(i*7%1000), 10)
		count += len(line)
		n, _ := strconv.Atoi(string(line[bytes.IndexByte(line, ':')+1:]))
		total += n
	}
	fmt.Println(total, count)
}
