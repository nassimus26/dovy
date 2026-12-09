// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in Go, written as main.dovy is: goroutines and buffered
// channels.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func stage(in <-chan int, out chan<- int) {
	for v := range in {
		out <- v + 1
	}
	close(out)
}

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	first := make(chan int, 64)
	last := first
	for i := 0; i < 4; i++ {
		next := make(chan int, 64)
		go stage(last, next)
		last = next
	}
	go func() {
		for i := 0; i < size; i++ {
			first <- i
		}
		close(first)
	}()
	sum := 0
	for v := range last {
		sum += v
	}
	fmt.Println(sum)
}
