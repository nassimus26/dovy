// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in Go at its best: main.go with the name made in one buffer and
// looked up from it, and the standard library's typed sort.

package main

import (
	"fmt"
	"os"
	"slices"
	"strconv"
	"strings"
)

const products = 1000

type product struct {
	price, stock int64
}

func main() {
	size := int64(1000)
	if len(os.Args) > 1 {
		size, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	customers := size/10 + 1
	shelf := map[string]*product{}
	for k := int64(0); k < products; k++ {
		shelf["sku-"+strconv.FormatInt(k, 10)] = &product{1 + k%97, 50 + k%50}
	}
	revenue := map[string]*int64{}
	orders := map[int64][]int64{}
	pairs := map[int64]struct{}{}
	var rejected, removed, restocks int64
	var name []byte
	x := int64(1)
	for n := int64(0); n < size; n++ {
		x = x * 48271 % 2147483647
		c := x % customers
		k := x / 13 % products
		qty := 1 + x/7%5
		name = strconv.AppendInt(append(name[:0], "sku-"...), k, 10)
		p, ok := shelf[string(name)]
		if !ok {
			shelf[string(name)] = &product{1 + k%97, 100}
			restocks++
			continue
		}
		if p.stock < qty {
			rejected++
			delete(shelf, string(name))
			removed++
			continue
		}
		p.stock -= qty
		total := qty * p.price
		if r := revenue[string(name)]; r != nil {
			*r += total
		} else {
			revenue[string(name)] = &total
		}
		orders[c] = append(orders[c], total)
		pairs[c*products+k] = struct{}{}
	}
	type ranked struct {
		name string
		r    int64
	}
	var ranks []ranked
	for name, r := range revenue {
		ranks = append(ranks, ranked{name, *r})
	}
	slices.SortFunc(ranks, func(a, b ranked) int {
		if a.r != b.r {
			return int(b.r - a.r)
		}
		return strings.Compare(a.name, b.name)
	})
	for i := 0; i < 3 && i < len(ranks); i++ {
		fmt.Println(ranks[i].name, ranks[i].r)
	}
	best, bestSpent := int64(-1), int64(-1)
	for c, totals := range orders {
		var spent int64
		for _, t := range totals {
			spent += t
		}
		if spent > bestSpent || (spent == bestSpent && c < best) {
			best, bestSpent = c, spent
		}
	}
	mine := append([]int64(nil), orders[best]...)
	slices.Sort(mine)
	var stockLeft int64
	for _, p := range shelf {
		stockLeft += p.stock
	}
	fmt.Println(len(orders), best, bestSpent, mine[len(mine)/2])
	fmt.Println(len(pairs), rejected, removed, restocks, stockLeft)
}
