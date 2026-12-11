// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in Go, written as main.dovy is: the line built from its parts,
// strings.Split, strconv.Atoi.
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
	total, bytes := 0, 0
	for i := 0; i < size; i++ {
		line := "item-" + strconv.Itoa(i) + ":" + strconv.Itoa(i*7%1000)
		bytes += len(line)
		fields := strings.Split(line, ":")
		n, _ := strconv.Atoi(fields[1])
		total += n
	}
	fmt.Println(total, bytes)
}
