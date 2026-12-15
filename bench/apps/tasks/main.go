// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in Go, written as main.dovy is: SIZE goroutines, one per job, each
// computing the Collatz length of its number and sending it on a channel
// of 1024, while the main goroutine receives every result.

package main

import (
	"fmt"
	"os"
	"strconv"
)

func collatz(n int64) int64 {
	var steps int64
	for n != 1 {
		if n%2 == 0 {
			n /= 2
		} else {
			n = 3*n + 1
		}
		steps++
	}
	return steps
}

func main() {
	var size int64 = 1000
	if len(os.Args) > 1 {
		size, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	results := make(chan int64, 1024)
	go func() {
		for i := int64(0); i < size; i++ {
			go func(i int64) { results <- collatz(i + 1) }(i)
		}
	}()
	var total, longest int64
	for i := int64(0); i < size; i++ {
		steps := <-results
		total += steps
		if steps > longest {
			longest = steps
		}
	}
	fmt.Println(total, longest)
}
