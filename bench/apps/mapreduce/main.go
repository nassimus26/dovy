// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in Go, written as main.dovy is: SIZE numbers split into four
// equal ranges, one goroutine each (Go runs them on OS threads in
// parallel). A worker tests each of its numbers for primality by trial
// division and counts the primes per bucket in a map of its own; main
// merges the four maps.
package main

import (
	"fmt"
	"os"
	"sort"
	"strconv"
	"sync"
)

const workers = 4
const buckets = 5000

func isPrime(v int64) bool {
	if v < 2 {
		return false
	}
	if v%2 == 0 {
		return v == 2
	}
	for d := int64(3); d*d <= v; d += 2 {
		if v%d == 0 {
			return false
		}
	}
	return true
}

func work(lo, hi int64) map[int64]int64 {
	counts := map[int64]int64{}
	for i := lo; i < hi; i++ {
		x := (i + 1) * 2654435761 % 4294967291
		if isPrime(x % 100000000) {
			counts[x%buckets]++
		}
	}
	return counts
}

func main() {
	size := int64(1000)
	if len(os.Args) > 1 {
		size, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	parts := make([]map[int64]int64, workers)
	var wg sync.WaitGroup
	for w := int64(0); w < workers; w++ {
		wg.Add(1)
		go func(w int64) {
			defer wg.Done()
			parts[w] = work(w*size/workers, (w+1)*size/workers)
		}(w)
	}
	wg.Wait()
	merged := map[int64]int64{}
	for _, part := range parts {
		for key, n := range part {
			merged[key] += n
		}
	}
	var primes, best, check int64
	keys := make([]int64, 0, len(merged))
	for key, n := range merged {
		primes += n
		if n > best {
			best = n
		}
		keys = append(keys, key)
	}
	sort.Slice(keys, func(a, b int) bool { return keys[a] < keys[b] })
	for _, key := range keys {
		check = (check*31 + key*merged[key]) % 1000000007
	}
	fmt.Println(len(merged), primes, best, check)
}
