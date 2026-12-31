// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The same as main.dovy with gopkg.in/yaml.v3.
package main

import (
	"fmt"
	"math"
	"os"
	"strings"
	"time"

	"gopkg.in/yaml.v3"
)

type Customer struct {
	Name string
	City string
	Vip  bool
}
type Line struct {
	Sku   string
	Count int
	Price float64
}
type Order struct {
	Id       int
	Customer Customer
	Note     string
	Tags     []string
	Lines    []Line
}
type Orders struct{ Orders []Order }

func text(orders int) string {
	x := 42
	next := func(n int) int {
		x = (x*1103515245 + 12345) % 2147483648
		return x / 65536 % n
	}
	names := []string{"Alice Martin", "Bruno Costa", "Chloé Dupont", "David Stone"}
	cities := []string{"Paris", "Lyon", "Berlin", "Oslo"}
	tags := []string{"new", "gift", "express", "fragile"}
	var out strings.Builder
	out.WriteString("# The orders of the day\norders:\n")
	for i := 1; i <= orders; i++ {
		fmt.Fprintf(&out, "  - id: %d\n    customer:\n", i*1000+next(1000))
		fmt.Fprintf(&out, "      name: %s\n", names[next(4)])
		fmt.Fprintf(&out, "      city: %s  # where it goes\n", cities[next(4)])
		fmt.Fprintf(&out, "      vip: %t\n", next(2) == 1)
		fmt.Fprintf(&out, "    note: \"Leave at door %d: \\\"ring\\\" twice\"\n", next(100))
		a, b := tags[next(4)], tags[next(4)]
		fmt.Fprintf(&out, "    tags: [%s, %s]\n    lines:\n", a, b)
		for k := next(3); k >= 0; k-- {
			fmt.Fprintf(&out, "      - sku: A%d\n", next(9000)+1000)
			fmt.Fprintf(&out, "        count: %d\n", next(20)+1)
			whole := next(300)
			fmt.Fprintf(&out, "        price: %d.%d\n", whole, next(9)+1)
		}
	}
	return out.String()
}

func check(v any) int {
	n := 1
	switch v := v.(type) {
	case []any:
		for _, i := range v {
			n += check(i)
		}
		return n
	case map[string]any:
		for k, i := range v {
			n += len(k) + check(i)
		}
		return n
	case string:
		return len(v)
	case int:
		return v
	case float64:
		return int(math.Round(v * 10))
	case bool:
		if v {
			return 1
		}
	}
	return 0
}

func checkOrders(o Orders) int {
	n := 0
	for _, a := range o.Orders {
		n += a.Id + len(a.Note) + len(a.Customer.Name) + len(a.Tags)
		for _, l := range a.Lines {
			n += l.Count + len(l.Sku) + int(math.Round(l.Price*10))
		}
	}
	return n
}

func measure[T any](name string, size, turns int, check func(T) int, work func() T) {
	last := work()
	start := time.Now()
	for i := 0; i < turns; i++ {
		last = work()
	}
	ns := float64(time.Since(start).Nanoseconds()) / float64(turns)
	fmt.Println(name, size, ns, check(last))
}

func must(err error) {
	if err != nil {
		panic(err)
	}
}

func main() {
	for _, orders := range []int{10, 2000} {
		source := []byte(text(orders))
		turns := max(3, 2000/orders)
		fmt.Fprintln(os.Stderr, "size", orders, len(source))
		decode := func(b []byte) (o Orders) { must(yaml.Unmarshal(b, &o)); return }
		measure("parse", orders, turns, func(v any) int { return check(v) }, func() (v any) { must(yaml.Unmarshal(source, &v)); return })
		measure("decode", orders, turns, checkOrders, func() Orders { return decode(source) })
		all := decode(source)
		measure("encode", orders, turns, func(b []byte) int { return checkOrders(decode(b)) }, func() []byte { b, err := yaml.Marshal(all); must(err); return b })
	}
}
