# Calling Go

**Level 15 · Advanced.** Using Go's standard library and Go modules from Dovy, with types the compiler checks, and Dovy libraries from Go.

Go has a large standard library and many well-tested modules. A Dovy program uses them with one `import go`: `dovy` asks the Go toolchain to compile the packages the program imports, reads their API from what Go compiled, and writes typed bindings, so nobody writes cgo, C or a header. This tutorial needs Go 1.21 or newer (`go version`); [15.11](../spec/15-interop.md#1511-go) has the details.

## Go's standard library

Go's standard library needs no dependency. Its packages are imported by their path:

```kotlin dovy
import go "strings"
import go "strconv"

fun main() {
    print(strings.ToUpper("héllo, go"))
    print(strings.Fields("  one two   three "))
    print(strconv.Quote("tab\there"))
    match strconv.Atoi("x42") {
        Ok(n) -> print(n)
        Err(e) -> print("${e.message} (${e.type})")
    }
}
```

```text
HÉLLO, GO
[one, two, three]
"tab\there"
strconv.Atoi: parsing "x42": invalid syntax (*strconv.NumError)
```

Go's types become Dovy's: `string` is `String`, `[]string` is `List<String>`, `int` is `Int`. A Go function whose last result is an `error` returns a `Result`, so `match` and `?` work on it, and the `GoError` holds Go's message and the error's Go type.

## A Go module of your own

Go code of your project lives in a Go module, here in `go/geom` of a project `shapes`:

```gomod
// file: shapes/go/geom/go.mod
module example.com/geom

go 1.22
```

```go
// file: shapes/go/geom/geom.go
// Package geom measures shapes.
package geom

import (
	"errors"
	"fmt"
	"math"
)

// Shape is a regular polygon.
type Shape struct {
	Name  string
	Sides int
	Side  float64
}

// NewShape makes a regular polygon.
func NewShape(name string, sides int, side float64) *Shape {
	return &Shape{Name: name, Sides: sides, Side: side}
}

// Perimeter is the length around the shape.
func (s *Shape) Perimeter() float64 { return float64(s.Sides) * s.Side }

// Area is the area of the regular polygon, to three decimals.
func (s *Shape) Area() float64 {
	n := float64(s.Sides)
	area := n * s.Side * s.Side / (4 * math.Tan(math.Pi/n))
	return math.Round(area*1000) / 1000
}

func (s *Shape) String() string { return fmt.Sprintf("%s(%d×%g)", s.Name, s.Sides, s.Side) }

// ErrTooFew is returned for a polygon with fewer than three sides.
var ErrTooFew = errors.New("a polygon needs three sides")

// Parse reads "name sides side", like "square 4 2".
func Parse(text string) (*Shape, error) {
	var s Shape
	if _, err := fmt.Sscanf(text, "%s %d %g", &s.Name, &s.Sides, &s.Side); err != nil {
		return nil, err
	}
	if s.Sides < 3 {
		return nil, ErrTooFew
	}
	return &s, nil
}

// Total adds the areas of the shapes.
func Total(shapes []*Shape) float64 {
	t := 0.0
	for _, s := range shapes {
		t += s.Area()
	}
	return t
}

// Root is the square root of x, and panics on a negative x.
func Root(x float64) float64 {
	if x < 0 {
		panic(fmt.Sprintf("Root(%g): negative", x))
	}
	return math.Sqrt(x)
}
```

`dovy add --go` adds the module to the project:

```text
shapes$ dovy add --go --path go/geom
Added go example.com/geom go/geom
  use  import go "example.com/geom"
```

It wrote `[go-dependencies]` into `dovy.toml`:

```toml
[go-dependencies]
"example.com/geom" = { path = "go/geom" }
```

The program imports the package by its path, and calls it by its last element, `geom`:

```kotlin dovy
// file: shapes/src/main.dovy
import go "example.com/geom"
import go "errors"

fun main() {
    let square = geom.NewShape("square", 4, 2.0) ?? fail("no shape")
    print("$square: perimeter ${square.Perimeter()}, area ${square.Area()}")
    square.setSide(3.0)
    print("${square.Name()} now has sides of ${square.Side()}")

    for text in ["hexagon 6 1", "line 2 5", "circle"] {
        match geom.Parse(text) {
            Ok(s) -> print("parsed $s")
            Err(e) if errors.Is(e.value, geom.ErrTooFew()) -> print("too few sides: ${e.message}")
            Err(e) -> print("not a shape: ${e.message}")
        }
    }
    let shapes: List<geom.Shape?> = [square, geom.NewShape("triangle", 3, 1.0)]
    print("total area ${geom.Total(shapes)}")
}
```

```text
shapes$ dovy run
square(4×2): perimeter 8, area 4
square now has sides of 3
parsed hexagon(6×1)
too few sides: a polygon needs three sides
not a shape: EOF
total area 9.433
```

What happened:

- `geom.Shape` is a Dovy class that holds the Go value. Go keeps the value alive while Dovy holds it, and lets it go when the Dovy object goes away. Its methods are methods, and its exported fields have a getter (`Name()`) and a setter (`setName`).
- `NewShape` returns a Go pointer, which may be `nil`, so its type is `Shape?`; `?? fail(...)` says that a `nil` here is a bug.
- Printing a Go value prints what Go's `fmt.Print` prints, here through the `String` method.
- `e.value` is the Go error itself, so Go's `errors.Is` compares it with `geom.ErrTooFew`. A package variable is a function that reads it.
- The first `dovy run` builds the Go code into one archive linked into the program. Later builds skip Go until a Go file, a module or the Go version changes.

## Panics and fibers

A Go panic does not cross into Dovy: it fails the calling fiber, which `catchFailure` turns into an `Err`, like any failure. Go calls from several fibers run in parallel:

```kotlin dovy
// file: shapes/src/main.dovy
import go "example.com/geom"

fun main() {
    match catchFailure({ geom.Root(-4.0) }) {
        Ok(r) -> print(r)
        Err(e) -> print(e.message.lines()[0])
    }
    var tasks: List<Task<f64>> = []
    for i in 1..100 {
        tasks.add(async { geom.Root(f64(i * i)) })
    }
    var total = 0.0
    for t in tasks {
        total += await t
    }
    print(total)
}
```

```text
shapes$ dovy run
Go panic: Root(-4): negative
5050
```

## Functions, channels and buffers

A Go function that takes a `func` takes a Dovy lambda, a Go channel with a direction is a Dovy `Channel`, and a `[]byte` that Go fills is written with `&`. Two more Go functions in the module show the first two:

```go
// file: shapes/go/geom/more.go
package geom

// Scale replaces the side of each shape by what f gives for it.
func Scale(shapes []*Shape, f func(name string, side float64) float64) {
	for _, s := range shapes {
		s.Side = f(s.Name, s.Side)
	}
}

// Sides sends the number of sides of each shape, then closes the channel.
func Sides(shapes []*Shape) <-chan int {
	ch := make(chan int)
	go func() {
		for _, s := range shapes {
			ch <- s.Sides
		}
		close(ch)
	}()
	return ch
}
```

```kotlin dovy
// file: shapes/src/main.dovy
import go "example.com/geom"
import go "strings"
import go "bytes"

fun main() {
    print(strings.Map({ c -> if c == 'o' { '0' } else { c } }, "go dovy go"))

    let shapes: List<geom.Shape?> = [geom.NewShape("square", 4, 2.0), geom.NewShape("hexagon", 6, 1.0)]
    let factor = 1.5
    geom.Scale(shapes, { name, side -> if name == "square" { side * factor } else { side } })
    print(shapes.map { it?.Side() ?? 0.0 })

    var total = 0
    for n in geom.Sides(shapes) {
        total += n
    }
    print("$total sides")

    let data = "hello, go".bytes()
    let reader = bytes.NewReader(data) ?? fail("no reader")
    var buf = Bytes.zeros(5)
    print(reader.Read(&buf))
    print(buf.decodeUtf8() ?? "")
}
```

```text
shapes$ dovy run
g0 d0vy g0
[3, 1]
10 sides
Ok(5)
hello
```

What happened:

- `Scale` takes a `(shared (String, f64) -> f64)?`: Go calls the lambda for each shape, and `null` would be Go's `nil`. It is `shared` because Go may call it from any goroutine, so it may capture `factor`, a `let`, but not a `var`. A lambda for a Go func whose last result is an `error` returns a `Result`, and `Err(golang.error("why"))` is the error Go gets. A Go func that Go returns is a Dovy function too, which calls Go and stays on the fiber that has it, like any Go value.
- `Sides` returns a `Channel<Int>`: a goroutine moves what Go sends into it, and closes it when Go closes its channel, which ends the `for`. A `Channel` passed where Go takes a `<-chan T` goes the other way.
- `Read` takes `buf` as `inout Bytes`: Go writes into it, and the bytes come back to `buf`. `NewReader` takes a plain `Bytes`: the bridge reads Go's source, and a `[]byte` that Go never writes, through every function it is passed to, is not `inout`.

## Modules from the internet

A published module is added by a package path, at its newest version or the one after `@`:

```bash
dovy add --go github.com/google/uuid
dovy add --go golang.org/x/text/language@v0.21.0
```

`dovy add --go` asks Go which module holds the package and writes its version into `[go-dependencies]`; Go downloads it from its module proxy at the first build, and the checksums of every module go into `dovy.lock`, which you commit. `dovy vendor` copies the Go modules into `vendor/go`, which later builds use without Go's module cache or the network. `dovy remove --go github.com/google/uuid` takes it out. `[go] version = "1.23.4"` in `dovy.toml` pins the Go release, which Go fetches by itself.

Generic Go functions and types are bound for the instances you name in `[go] instantiate`: `instantiate = ["slices.Max[[]int]", "slices.Index[[]string] as IndexOf"]` gives `slices.Max_ints([3, 9, 2])` and `slices.IndexOf(names, "y")`. A type argument Go would infer, such as the `E` of `S ~[]E`, may be left out.

## Dovy from Go

The other way works too. A Dovy C library ([15.2](../spec/15-interop.md#152-c)) whose manifest names a Go module path also writes a Go package:

```toml
[lib]
type = "c"
go = "example.com/mathlib"
```

`dovy build` writes `go/mathlib/` beside the library: a `go.mod`, the archive and a `mathlib.go` with a Go function for each `@Export` function, `mathlib_add` becoming `mathlib.Add`. A Go program requires it with a `replace` to that folder and calls Dovy from any goroutine.

## What to remember

- `import go "path"` binds a Go package; Go's standard library needs nothing more, other modules go in `[go-dependencies]` with `dovy add --go`.
- Scalars, strings, byte slices, slices and maps are copied into Dovy types; every other Go value is a handle class, nullable where Go allows `nil`.
- A Go `func` parameter takes a `shared` Dovy lambda or `null`, a Go func result is a Dovy function, a Go channel whose direction is known is a `Channel<T>`, and a `[]byte` parameter Go writes into is `inout Bytes` (`&buf`), which gets what Go wrote.
- Generic Go functions and types are bound for the instances `[go] instantiate` names.
- An `error` result is a `Result<T, golang.GoError>`; a panic fails the fiber.
- A Go value stays on one fiber, unless `[go] concurrent` names its type.
- Every Go package of a program shares one Go runtime, built into the executable.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
