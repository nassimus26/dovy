// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// n-body in Go at its best: the four planets are the four lanes of a
// vector, one vector for each coordinate. The ten pairs are the sun with
// each planet, each planet with its neighbour in the ring of four, and each
// with the one across, so a step takes three square roots of four lanes.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"math"
	"os"
	. "simd/archsimd"
	"strconv"
)

const solarMass = 4 * 3.141592653589793 * 3.141592653589793
const daysPerYear = 365.24
const dt = 0.01

type V = Float64x4

func of(a, b, c, d float64) V { return LoadFloat64x4Array(&[4]float64{a, b, c, d}) }

func array(v V) (a [4]float64) {
	v.StoreArray(&a)
	return
}

func sum(v V) float64 {
	half := v.GetLo().Add(v.GetHi())
	return half.GetElem(0) + half.GetElem(1)
}

func magnitude(dx, dy, dz, step V) V {
	d2 := dx.MulAdd(dx, dy.MulAdd(dy, dz.Mul(dz)))
	return step.Div(d2.Mul(d2.Sqrt()))
}

type system struct {
	sx, sy, sz, svx, svy, svz float64
	x, y, z, vx, vy, vz, mass V
}

func (s *system) energy() float64 {
	m, x, y, z := array(s.mass), array(s.x), array(s.y), array(s.z)
	v2 := array(s.vx.Mul(s.vx).Add(s.vy.Mul(s.vy)).Add(s.vz.Mul(s.vz)))
	ClearAVXUpperBits()
	e := 0.5 * solarMass * (s.svx*s.svx + s.svy*s.svy + s.svz*s.svz)
	for i := range 4 {
		e += 0.5 * m[i] * v2[i]
		dx, dy, dz := s.sx-x[i], s.sy-y[i], s.sz-z[i]
		e -= solarMass * m[i] / math.Sqrt(dx*dx+dy*dy+dz*dz)
		for j := i + 1; j < 4; j++ {
			dx, dy, dz := x[i]-x[j], y[i]-y[j], z[i]-z[j]
			e -= m[i] * m[j] / math.Sqrt(dx*dx+dy*dy+dz*dz)
		}
	}
	return e
}

func (s *system) run(steps int) {
	nextOrder := LoadUint64x4Array(&[4]uint64{1, 2, 3, 0})
	backOrder := LoadUint64x4Array(&[4]uint64{3, 0, 1, 2})
	acrossOrder := LoadUint64x4Array(&[4]uint64{2, 3, 0, 1})
	step, sun := BroadcastFloat64x4(dt), BroadcastFloat64x4(solarMass)
	x, y, z, vx, vy, vz, mass := s.x, s.y, s.z, s.vx, s.vy, s.vz, s.mass
	// The sun's numbers fill whole vectors: a scalar operation between
	// vector ones is slow, since Go makes it with the older instructions.
	sx, sy, sz := BroadcastFloat64x4(s.sx), BroadcastFloat64x4(s.sy), BroadcastFloat64x4(s.sz)
	svx, svy, svz := BroadcastFloat64x4(s.svx), BroadcastFloat64x4(s.svy), BroadcastFloat64x4(s.svz)
	nextMass, acrossMass := mass.Permute(nextOrder), mass.Permute(acrossOrder)
	for range steps {
		// The sun and each planet.
		ax, ay, az := sx.Sub(x), sy.Sub(y), sz.Sub(z)
		a := magnitude(ax, ay, az, step)
		pull, push := mass.Mul(a), sun.Mul(a)
		// The sum of the lanes, in every lane.
		px, py, pz := ax.Mul(pull), ay.Mul(pull), az.Mul(pull)
		px, py, pz = px.Add(px.Permute(acrossOrder)), py.Add(py.Permute(acrossOrder)), pz.Add(pz.Permute(acrossOrder))
		svx = svx.Sub(px.Add(px.Permute(nextOrder)))
		svy = svy.Sub(py.Add(py.Permute(nextOrder)))
		svz = svz.Sub(pz.Add(pz.Permute(nextOrder)))
		// Each planet and the next one: one side now, the other turned back.
		bx, by, bz := x.Sub(x.Permute(nextOrder)), y.Sub(y.Permute(nextOrder)), z.Sub(z.Permute(nextOrder))
		b := magnitude(bx, by, bz, step)
		mine, theirs := nextMass.Mul(b), mass.Mul(b)
		// Each planet and the one across.
		cx, cy, cz := x.Sub(x.Permute(acrossOrder)), y.Sub(y.Permute(acrossOrder)), z.Sub(z.Permute(acrossOrder))
		far := acrossMass.Mul(magnitude(cx, cy, cz, step))
		vx = ax.MulAdd(push, vx).Sub(bx.Mul(mine)).Add(bx.Mul(theirs).Permute(backOrder)).Sub(cx.Mul(far))
		vy = ay.MulAdd(push, vy).Sub(by.Mul(mine)).Add(by.Mul(theirs).Permute(backOrder)).Sub(cy.Mul(far))
		vz = az.MulAdd(push, vz).Sub(bz.Mul(mine)).Add(bz.Mul(theirs).Permute(backOrder)).Sub(cz.Mul(far))
		sx, sy, sz = svx.MulAdd(step, sx), svy.MulAdd(step, sy), svz.MulAdd(step, sz)
		x, y, z = vx.MulAdd(step, x), vy.MulAdd(step, y), vz.MulAdd(step, z)
	}
	*s = system{array(sx)[0], array(sy)[0], array(sz)[0], array(svx)[0], array(svy)[0], array(svz)[0], x, y, z, vx, vy, vz, mass}
	ClearAVXUpperBits()
}

func main() {
	n := 1000
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	year := BroadcastFloat64x4(daysPerYear)
	s := system{
		x:    of(4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971148509165e+01),
		y:    of(-1.16032004402742839e+00, 4.12479856412430479e+00, -1.51111514016986312e+01, -2.59193146099879641e+01),
		z:    of(-1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655734e-01, 1.79258772950371181e-01),
		vx:   of(1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03).Mul(year),
		vy:   of(7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03).Mul(year),
		vz:   of(-6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05).Mul(year),
		mass: of(9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05).Mul(BroadcastFloat64x4(solarMass)),
	}
	s.svx = -sum(s.vx.Mul(s.mass)) / solarMass
	s.svy = -sum(s.vy.Mul(s.mass)) / solarMass
	s.svz = -sum(s.vz.Mul(s.mass)) / solarMass
	fmt.Println(strconv.FormatFloat(s.energy(), 'g', -1, 64))
	s.run(n)
	fmt.Println(strconv.FormatFloat(s.energy(), 'g', -1, 64))
}
