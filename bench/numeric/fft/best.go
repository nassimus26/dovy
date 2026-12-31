// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Go at its best: the same radix-2 transform, with the roots of each
// pass side by side in one table (those of the pass of half width h start
// at h), and the butterflies done four at a time.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"math"
	"os"
	. "simd/archsimd"
	"strconv"
)

const rounds = 5

func fft(re, im, wr, wi []float64, inverse bool) {
	n := len(re)
	j := 0
	for i := 1; i < n; i++ {
		bit := n / 2
		for j&bit != 0 {
			j ^= bit
			bit /= 2
		}
		j |= bit
		if i < j {
			re[i], re[j] = re[j], re[i]
			im[i], im[j] = im[j], im[i]
		}
	}
	ClearAVXUpperBits() // what follows is scalar
	sign := 1.0
	if inverse {
		sign = -1.0
	}
	for half := 1; half < n; half *= 2 {
		wr, wi := wr[half:2*half], wi[half:2*half]
		if half >= 4 {
			butterflies(re, im, wr, wi, sign)
			continue
		}
		for start := 0; start < n; start += 2 * half {
			for k := range half {
				a, b := start+k, start+k+half
				c, s := wr[k], sign*wi[k]
				tr := re[b]*c - im[b]*s
				ti := re[b]*s + im[b]*c
				re[b], im[b] = re[a]-tr, im[a]-ti
				re[a] += tr
				im[a] += ti
			}
		}
	}
}

// One pass of half width len(wr), a multiple of 4.
func butterflies(re, im, wr, wi []float64, sign float64) {
	half := len(wr)
	wi = wi[:half]
	signs := BroadcastFloat64x4(sign)
	for len(re) >= 2*half && len(im) >= 2*half {
		ra, rb, ia, ib := re[:half], re[half:2*half], im[:half], im[half:2*half]
		for k := 0; k+4 <= half; k += 4 {
			c, s := LoadFloat64x4(wr[k:]), LoadFloat64x4(wi[k:]).Mul(signs)
			xb, yb := LoadFloat64x4(rb[k:]), LoadFloat64x4(ib[k:])
			xa, ya := LoadFloat64x4(ra[k:]), LoadFloat64x4(ia[k:])
			tr := xb.Mul(c).Sub(yb.Mul(s))
			ti := xb.MulAdd(s, yb.Mul(c))
			xa.Sub(tr).Store(rb[k:])
			ya.Sub(ti).Store(ib[k:])
			xa.Add(tr).Store(ra[k:])
			ya.Add(ti).Store(ia[k:])
		}
		re, im = re[2*half:], im[2*half:]
	}
	ClearAVXUpperBits() // what follows is scalar
}

// The roots of every pass, in the order the passes read them.
func passes(w []float64, n int) []float64 {
	out := make([]float64, n)
	for half := n / 2; half >= 1; half /= 2 {
		for k := range half {
			out[half+k] = w[k*(n/2/half)]
		}
	}
	return out
}

func main() {
	n := 1024
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	re, im := make([]float64, n), make([]float64, n)
	x := 1
	for k := 0; k < n; k++ {
		x = x * 48271 % 2147483647
		re[k] = float64(x%2001-1000) / 1000.0
	}
	c, s := -1.0, 0.0
	for m := 2; m < n; m *= 2 {
		half := math.Sqrt((1.0 + c) / 2.0)
		if m == 2 {
			s = 1.0
		} else {
			s = s / (2.0 * half)
		}
		c = half
	}
	wr, wi := make([]float64, n/2), make([]float64, n/2)
	r, i := 1.0, 0.0
	for k := 0; k < n/2; k++ {
		wr[k], wi[k] = r, i
		next := float64(r*c) + float64(i*s)
		i = float64(i*c) - float64(r*s)
		r = next
	}
	wr, wi = passes(wr, n), passes(wi, n)
	scale := 1.0 / float64(n)
	for round := 0; round < rounds; round++ {
		fft(re, im, wr, wi, false)
		fft(re, im, wr, wi, true)
		for k := 0; k < n; k++ {
			re[k] *= scale
			im[k] *= scale
		}
	}
	fft(re, im, wr, wi, false)
	energy := 0.0
	for k := 0; k < n; k++ {
		energy += float64(re[k]*re[k]) + float64(im[k]*im[k])
	}
	fmt.Println(energy, re[1], im[1])
}
