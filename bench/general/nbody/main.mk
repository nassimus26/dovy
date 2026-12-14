// n-body in Mk, written as main.dovy and reference.c are: the five bodies
// of the Benchmarks Game, energy before and after n steps of 0.01.
import std.math

const Pi: f64 = 3.141592653589793
const SolarMass: f64 = 4.0 * Pi * Pi
const DaysPerYear: f64 = 365.24

struct State {
    x: [5]f64
    y: [5]f64
    z: [5]f64
    vx: [5]f64
    vy: [5]f64
    vz: [5]f64
    m: [5]f64
}

Energy(s: &State): f64 {
    var e := 0.0
    for i in 0..5 {
        e = e + 0.5 * s.m[i] * (s.vx[i] * s.vx[i] + s.vy[i] * s.vy[i] + s.vz[i] * s.vz[i])
        for j in i + 1..5 {
            dx := s.x[i] - s.x[j]
            dy := s.y[i] - s.y[j]
            dz := s.z[i] - s.z[j]
            e = e - s.m[i] * s.m[j] / math.Sqrt(dx * dx + dy * dy + dz * dz)
        }
    }
    return e
}

Advance(s: mut State, dt: f64) {
    for i in 0..5 {
        for j in i + 1..5 {
            dx := s.x[i] - s.x[j]
            dy := s.y[i] - s.y[j]
            dz := s.z[i] - s.z[j]
            d2 := dx * dx + dy * dy + dz * dz
            mag := dt / (d2 * math.Sqrt(d2))
            s.vx[i] = s.vx[i] - dx * s.m[j] * mag
            s.vy[i] = s.vy[i] - dy * s.m[j] * mag
            s.vz[i] = s.vz[i] - dz * s.m[j] * mag
            s.vx[j] = s.vx[j] + dx * s.m[i] * mag
            s.vy[j] = s.vy[j] + dy * s.m[i] * mag
            s.vz[j] = s.vz[j] + dz * s.m[i] * mag
        }
    }
    for i in 0..5 {
        s.x[i] = s.x[i] + dt * s.vx[i]
        s.y[i] = s.y[i] + dt * s.vy[i]
        s.z[i] = s.z[i] + dt * s.vz[i]
    }
}

export Main(sys: &System): WriteError!void {
    var n := 1000
    if sys.args.Len() > 1 {
        n = int(sys.args[1].ParseInt() else { 1000 })
    }
    var s := State(
        x: [0.0, 4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971148509165e+01],
        y: [0.0, -1.16032004402742839e+00, 4.12479856412430479e+00, -1.51111514016986312e+01, -2.59193146099879641e+01],
        z: [0.0, -1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655734e-01, 1.79258772950371181e-01],
        vx: [0.0, 1.66007664274403694e-03 * DaysPerYear, -2.76742510726862411e-03 * DaysPerYear, 2.96460137564761618e-03 * DaysPerYear, 2.68067772490389322e-03 * DaysPerYear],
        vy: [0.0, 7.69901118419740425e-03 * DaysPerYear, 4.99852801234917238e-03 * DaysPerYear, 2.37847173959480950e-03 * DaysPerYear, 1.62824170038242295e-03 * DaysPerYear],
        vz: [0.0, -6.90460016972063023e-05 * DaysPerYear, 2.30417297573763929e-05 * DaysPerYear, -2.96589568540237556e-05 * DaysPerYear, -9.51592254519715870e-05 * DaysPerYear],
        m: [SolarMass, 9.54791938424326609e-04 * SolarMass, 2.85885980666130812e-04 * SolarMass, 4.36624404335156298e-05 * SolarMass, 5.15138902046611451e-05 * SolarMass],
    )
    var px := 0.0
    var py := 0.0
    var pz := 0.0
    for i in 0..5 {
        px = px + s.vx[i] * s.m[i]
        py = py + s.vy[i] * s.m[i]
        pz = pz + s.vz[i] * s.m[i]
    }
    s.vx[0] = -px / SolarMass
    s.vy[0] = -py / SolarMass
    s.vz[0] = -pz / SolarMass
    before := Energy(&s)
    for _ in 0..n {
        Advance(mut s, 0.01)
    }
    after := Energy(&s)
    try sys.Print("{before}\n{after}\n", (before, after))
}
