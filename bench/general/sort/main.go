// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in Go, written as main.dovy is, with the standard stable sort.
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
	records := []Record{}
	numbers := []int{}
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		records = append(records, Record{i, x % 1000})
		numbers = append(numbers, x)
	}
	byScore := slices.Clone(records)
	slices.SortStableFunc(byScore, func(a, b Record) int { return a.score - b.score })
	check := 0
	for _, r := range byScore {
		check = (check*31 + r.id) % 1000000007
	}
	sorted := slices.Clone(numbers)
	slices.Sort(sorted)
	fmt.Println(check, sorted[0], sorted[size/2], sorted[size-1])
}
