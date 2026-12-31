// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The same operations as main.dovy with Go's math/big: every operation
// makes a new number, as Dovy's do, since `big.Int` values are what a
// program keeps.
package main

import (
	"fmt"
	"math/big"
	"time"
)

func digits(n, seed int) string {
	x := seed
	out := make([]byte, 0, n)
	for i := 0; i < n; i++ {
		x = (x*1103515245 + 12345) % 2147483648
		d := x / 65536 % 10
		if i == 0 && d == 0 {
			d = 7
		}
		out = append(out, byte('0'+d))
	}
	return string(out)
}

func number(n, seed int) *big.Int {
	v, _ := new(big.Int).SetString(digits(n, seed), 10)
	return v
}

func of(n int) *big.Int { return big.NewInt(int64(n)) }

func check(x *big.Int) int64 { return new(big.Int).Rem(x, of(1000000007)).Int64() }

func measure(name string, n, turns int, work func() *big.Int) {
	last := work()
	start := time.Now()
	for i := 0; i < turns; i++ {
		last = work()
	}
	ns := float64(time.Since(start).Nanoseconds()) / float64(turns)
	fmt.Println(name, n, ns, check(last))
}

func main() {
	for _, n := range []int{9, 18, 40, 100, 300, 1000, 3000, 10000, 30000} {
		a, b, wide, text := number(n, 1), number(n, 2), number(2*n, 3), digits(n, 1)
		linear := max(20, 3000000/(n+60))
		square := 30000000 / (n*n + 600)
		if n >= 1000 {
			square = 20000000 / (n * n / 8)
		}
		square = max(3, square)
		measure("add", n, linear, func() *big.Int { return new(big.Int).Add(a, b) })
		measure("sub", n, linear, func() *big.Int { return new(big.Int).Sub(a, b) })
		measure("mul", n, square, func() *big.Int { return new(big.Int).Mul(a, b) })
		measure("div", n, square, func() *big.Int { return new(big.Int).Quo(wide, b) })
		measure("mul_small", n, linear, func() *big.Int { return new(big.Int).Mul(a, of(7)) })
		measure("div_small", n, linear, func() *big.Int { return new(big.Int).Quo(a, of(7)) })
		measure("parse", n, max(3, linear/10), func() *big.Int { v, _ := new(big.Int).SetString(text, 10); return v })
		measure("show", n, max(3, linear/10), func() *big.Int { return of(len(a.String())) })
	}
	for _, bits := range []int{256, 1024, 2048} {
		n := bits * 30103 / 100000
		m := number(n, 5)
		m.Mul(m, of(10)).Add(m, of(7))
		e, g := number(n, 6), number(n, 7)
		measure("modpow", n, max(3, 300000000/(bits*bits*bits)), func() *big.Int { return new(big.Int).Exp(g, e, m) })
		measure("gcd", n, max(3, 3000000/(bits*bits/16)), func() *big.Int { return new(big.Int).GCD(nil, nil, g, e) })
	}
	measure("factorial", 2000, 5, func() *big.Int {
		f := of(1)
		for i := 1; i <= 2000; i++ {
			f = new(big.Int).Mul(f, of(i))
		}
		return f
	})
	measure("fibonacci", 20000, 5, func() *big.Int {
		x, y := of(0), of(1)
		for i := 0; i < 20000; i++ {
			x, y = y, new(big.Int).Add(x, y)
		}
		return x
	})
	measure("pidigits", 1000, 3, func() *big.Int { return pi(1000) })
}

func mul(a *big.Int, b int) *big.Int { return new(big.Int).Mul(a, of(b)) }
func add(a, b *big.Int) *big.Int     { return new(big.Int).Add(a, b) }
func quo(a, b *big.Int) *big.Int     { return new(big.Int).Quo(a, b) }

func pi(n int) *big.Int {
	num, acc, den, sum := of(1), of(0), of(1), of(0)
	for i, k := 0, 0; i < n; {
		k++
		k2 := 2*k + 1
		acc = mul(add(acc, mul(num, 2)), k2)
		den = mul(den, k2)
		num = mul(num, k)
		if num.Cmp(acc) > 0 {
			continue
		}
		d := quo(add(mul(num, 3), acc), den)
		if d.Cmp(quo(add(mul(num, 4), acc), den)) != 0 {
			continue
		}
		sum = add(sum, mul(d, i+1))
		i++
		acc = mul(new(big.Int).Sub(acc, new(big.Int).Mul(den, d)), 10)
		num = mul(num, 10)
	}
	return sum
}
