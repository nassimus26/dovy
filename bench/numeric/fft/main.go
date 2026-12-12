// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Go, written as main.dovy is, over two []float64.
package main

import (
	"fmt"
	"math"
	"os"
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
	sign := 1.0
	if inverse {
		sign = -1.0
	}
	for size := 2; size <= n; size *= 2 {
		half, step := size/2, n/size
		for start := 0; start < n; start += size {
			for k := 0; k < half; k++ {
				a, b := start+k, start+k+half
				c, s := wr[k*step], sign*wi[k*step]
				tr := float64(re[b]*c) - float64(im[b]*s)
				ti := float64(re[b]*s) + float64(im[b]*c)
				re[b] = re[a] - tr
				im[b] = im[a] - ti
				re[a] = re[a] + tr
				im[a] = im[a] + ti
			}
		}
	}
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
