// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in Go, written as main.dovy is: an order book over the
// built-in maps and slices. The shelf maps a product name to its price
// and stock; SIZE orders from a Lehmer generator look their product up by
// name, sell from its stock or reject the order and take the product off
// the shelf, which the next order for it puts back. Sales go to a map of
// revenue per name, a map from customer to the slice of their order
// totals, and a set (a map to struct{}) of (customer, product) pairs.
package main

import (
	"fmt"
	"os"
	"sort"
	"strconv"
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
	revenue := map[string]int64{}
	orders := map[int64][]int64{}
	pairs := map[int64]struct{}{}
	var rejected, removed, restocks int64
	x := int64(1)
	for n := int64(0); n < size; n++ {
		x = x * 48271 % 2147483647
		c := x % customers
		k := x / 13 % products
		qty := 1 + x/7%5
		name := "sku-" + strconv.FormatInt(k, 10)
		p, ok := shelf[name]
		if !ok {
			shelf[name] = &product{1 + k%97, 100}
			restocks++
			continue
		}
		if p.stock < qty {
			rejected++
			delete(shelf, name)
			removed++
			continue
		}
		p.stock -= qty
		total := qty * p.price
		revenue[name] += total
		orders[c] = append(orders[c], total)
		pairs[c*products+k] = struct{}{}
	}
	type ranked struct {
		name string
		r    int64
	}
	var ranks []ranked
	for name, r := range revenue {
		ranks = append(ranks, ranked{name, r})
	}
	sort.Slice(ranks, func(a, b int) bool {
		if ranks[a].r != ranks[b].r {
			return ranks[a].r > ranks[b].r
		}
		return ranks[a].name < ranks[b].name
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
	sort.Slice(mine, func(a, b int) bool { return mine[a] < mine[b] })
	var stockLeft int64
	for _, p := range shelf {
		stockLeft += p.stock
	}
	fmt.Println(len(orders), best, bestSpent, mine[len(mine)/2])
	fmt.Println(len(pairs), rejected, removed, restocks, stockLeft)
}
