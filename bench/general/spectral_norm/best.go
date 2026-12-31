// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in Go at its best: the terms of a row four at a time.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"math"
	"os"
	. "simd/archsimd"
	"strconv"
)

func multiply(v, out []float64, transposed bool) {
	n := len(v)
	one, half, four := BroadcastFloat64x4(1), BroadcastFloat64x4(0.5), BroadcastFloat64x4(4)
	first := LoadFloat64x4Array(&[4]float64{0, 1, 2, 3})
	for i := range out {
		row, column := BroadcastFloat64x4(float64(i)), first
		var sum Float64x4
		x := v
		for len(x) >= 4 {
			d := row.Add(column)
			a := d.Mul(d.Add(one)).Mul(half)
			if transposed {
				a = a.Add(column).Add(one)
			} else {
				a = a.Add(row).Add(one)
			}
			sum = sum.Add(LoadFloat64x4(x).Div(a))
			column = column.Add(four)
			x = x[4:]
		}
		var lanes [4]float64
		sum.StoreArray(&lanes)
		ClearAVXUpperBits() // what follows is scalar
		total := lanes[0] + lanes[1] + lanes[2] + lanes[3]
		for j := n - len(x); j < n; j++ {
			side := i
			if transposed {
				side = j
			}
			total += v[j] / float64((i+j)*(i+j+1)/2+side+1)
		}
		out[i] = total
	}
}

func timesAtA(v, out, tmp []float64) {
	multiply(v, tmp, false)
	multiply(tmp, out, true)
}

func main() {
	n := 100
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	u, v, tmp := make([]float64, n), make([]float64, n), make([]float64, n)
	for i := range u {
		u[i] = 1
	}
	for k := 0; k < 10; k++ {
		timesAtA(u, v, tmp)
		timesAtA(v, u, tmp)
	}
	vbv, vv := 0.0, 0.0
	for i := range u {
		vbv += u[i] * v[i]
		vv += v[i] * v[i]
	}
	fmt.Println(strconv.FormatFloat(math.Sqrt(vbv/vv), 'g', -1, 64))
}
