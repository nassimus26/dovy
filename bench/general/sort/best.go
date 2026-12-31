// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in Go at its best: the standard library's unstable sort, with the id
// after the score so that the order stays the same.
package main

import (
	"fmt"
	"os"
	"slices"
	"strconv"
)

type Record struct{ id, score int }

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	x := 1
	records := make([]Record, 0, size)
	numbers := make([]int, 0, size)
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		records = append(records, Record{i, x % 1000})
		numbers = append(numbers, x)
	}
	slices.SortFunc(records, func(a, b Record) int {
		if a.score != b.score {
			return a.score - b.score
		}
		return a.id - b.id
	})
	check := 0
	for _, r := range records {
		check = (check*31 + r.id) % 1000000007
	}
	slices.Sort(numbers)
	fmt.Println(check, numbers[0], numbers[size/2], numbers[size-1])
}
