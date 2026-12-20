// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The Go bridge generator of `import go` (chapter 15.11). Both compilers,
// crates/dovy_cli/src/gobridge.rs and compiler/src/driver/gobridge.dovy,
// build this one file with the Go toolchain and run it in the program's
// bridge module (`target/<profile>/go/bridge`):
//
//	dovy-gobridge -out DIR IMPORTPATH=PACKAGE...
//
// It reads each Go package's public API from the compiler's export data
// (`go list -export`), with its documentation from the sources, and writes
//
//   - into the bridge module, `bind_N.go`: one `//export`ed function per
//     bound Go function, method, field and constructor, which converts the
//     C arguments to Go values, calls, recovers a panic, and writes the
//     results into the caller's slots; and `dovyrt.go`, the conversions
//     and `main`, so that `go build -buildmode=c-archive` makes one archive
//     with one Go runtime for the whole program;
//   - into DIR, `PACKAGE.dovy`: the Dovy package `import go` binds, with
//     the Go names, Dovy types and documentation, which calls the bridge
//     through `@Foreign` functions. What it cannot bind is listed at its
//     end, with why, as `import c` lists it.
//
// The calling convention: every bridge function takes its arguments, then
// `ret`, a block of 8-byte slots the Dovy side allocated, and returns 0
// (done: the results are in the slots), 1 (the Go function returned a
// non-nil error: its message, type and value are in slots 0 to 4) or 2 (it
// panicked: the panic's text and Go's stack are in slots 0 to 3).
package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"go/ast"
	"go/constant"
	"go/doc"
	"go/importer"
	"go/parser"
	"go/token"
	"go/types"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
)

// Changing what is generated changes this, which makes every bridge stale.
const generatorVersion = "dovy-gobridge 2"

type listed struct {
	ImportPath string
	Name       string
	Dir        string
	Export     string
	GoFiles    []string
	Error      *struct{ Err string }
}

func main() {
	if len(os.Args) == 2 && os.Args[1] == "-version" {
		fmt.Println(generatorVersion)
		return
	}
	if len(os.Args) > 1 && os.Args[1] == "-header" {
		goPackage(os.Args[1:])
		return
	}
	out := ""
	var targets [][2]string
	for i := 1; i < len(os.Args); i++ {
		a := os.Args[i]
		if a == "-out" && i+1 < len(os.Args) {
			out = os.Args[i+1]
			i++
			continue
		}
		path, pkg, ok := strings.Cut(a, "=")
		if !ok {
			fatal("usage: dovy-gobridge -out DIR IMPORTPATH=PACKAGE...")
		}
		targets = append(targets, [2]string{path, pkg})
	}
	if out == "" || len(targets) == 0 {
		fatal("usage: dovy-gobridge -out DIR IMPORTPATH=PACKAGE...")
	}
	paths := make([]string, len(targets))
	for i, t := range targets {
		paths[i] = t[0]
	}
	pkgs, err := list(paths)
	if err != nil {
		fatal(err.Error())
	}
	fset := token.NewFileSet()
	imp := importer.ForCompiler(fset, "gc", func(path string) (io.ReadCloser, error) {
		p, ok := pkgs[path]
		if !ok || p.Export == "" {
			return nil, fmt.Errorf("no export data for %q", path)
		}
		return os.Open(p.Export)
	}).(types.ImporterFrom)
	g := &gen{bound: map[string]string{}, symbols: map[string]bool{}}
	for _, t := range targets {
		p := pkgs[t[0]]
		if p == nil {
			fatal(fmt.Sprintf("the Go package %q was not found", t[0]))
		}
		if p.Error != nil {
			fatal(fmt.Sprintf("the Go package %q: %s", t[0], p.Error.Err))
		}
		if p.Name == "main" {
			fatal(fmt.Sprintf("%q is a Go command (package main), not a package that can be imported", t[0]))
		}
		tp, err := imp.ImportFrom(t[0], ".", 0)
		if err != nil {
			fatal(fmt.Sprintf("the Go package %q: %v", t[0], err))
		}
		g.targets = append(g.targets, &target{path: t[0], dovy: t[1], pkg: tp, docs: docsOf(p)})
		g.bound[t[0]] = t[1]
	}
	files := map[string]string{"dovyrt.go": runtimeGo, "dovycb.go": callbackGo}
	for i, t := range g.targets {
		goText, dovyText := g.generate(i, t)
		files[fmt.Sprintf("bind_%d.go", i)] = goText
		if err := writeIfChanged(filepath.Join(out, t.dovy+".dovy"), dovyText); err != nil {
			fatal(err.Error())
		}
	}
	// Bindings of packages no longer imported go away with their files.
	old, _ := filepath.Glob("bind_*.go")
	for _, f := range old {
		if _, ok := files[f]; !ok {
			os.Remove(f)
		}
	}
	for name, text := range files {
		if err := writeIfChanged(name, text); err != nil {
			fatal(err.Error())
		}
	}
}

func fatal(msg string) {
	fmt.Fprintln(os.Stderr, msg)
	os.Exit(1)
}

func writeIfChanged(path, text string) error {
	if old, err := os.ReadFile(path); err == nil && string(old) == text {
		return nil
	}
	return os.WriteFile(path, []byte(text), 0o644)
}

// The packages and everything they import, with their export data.
func list(paths []string) (map[string]*listed, error) {
	args := append([]string{"list", "-e", "-export", "-deps", "-json=ImportPath,Name,Dir,Export,GoFiles,Error"}, paths...)
	cmd := exec.Command("go", args...)
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	text, err := cmd.Output()
	if err != nil {
		return nil, fmt.Errorf("go list: %v\n%s", err, strings.TrimSpace(stderr.String()))
	}
	out := map[string]*listed{}
	dec := json.NewDecoder(bytes.NewReader(text))
	for dec.More() {
		var p listed
		if err := dec.Decode(&p); err != nil {
			return nil, err
		}
		out[p.ImportPath] = &p
	}
	return out, nil
}

// The documentation of the package's names, `Name` or `Type.Member`.
func docsOf(p *listed) map[string]string {
	out := map[string]string{}
	fset := token.NewFileSet()
	var files []*ast.File
	for _, f := range p.GoFiles {
		if parsed, err := parser.ParseFile(fset, filepath.Join(p.Dir, f), nil, parser.ParseComments); err == nil {
			files = append(files, parsed)
		}
	}
	if len(files) == 0 {
		return out
	}
	d, err := doc.NewFromFiles(fset, files, p.ImportPath)
	if err != nil {
		return out
	}
	out[""] = d.Doc
	add := func(name, text string) {
		if text != "" {
			out[name] = text
		}
	}
	for _, f := range d.Funcs {
		add(f.Name, f.Doc)
	}
	for _, c := range append(d.Consts, d.Vars...) {
		for _, n := range c.Names {
			add(n, c.Doc)
		}
	}
	for _, t := range d.Types {
		add(t.Name, t.Doc)
		for _, f := range append(t.Funcs, t.Methods...) {
			if f.Recv != "" {
				add(t.Name+"."+f.Name, f.Doc)
			} else {
				add(f.Name, f.Doc)
			}
		}
		for _, c := range t.Consts {
			for _, n := range c.Names {
				add(n, c.Doc)
			}
		}
		if spec, ok := t.Decl.Specs[0].(*ast.TypeSpec); ok {
			if st, ok := spec.Type.(*ast.StructType); ok {
				for _, f := range st.Fields.List {
					for _, n := range f.Names {
						text := f.Doc.Text()
						if text == "" {
							text = f.Comment.Text()
						}
						add(t.Name+"."+n.Name, text)
					}
				}
			}
		}
	}
	return out
}

type target struct {
	path string
	dovy string
	pkg  *types.Package
	docs map[string]string
}

type gen struct {
	targets []*target
	// The Dovy package of each Go package imported with `import go`.
	bound   map[string]string
	symbols map[string]bool
	// While one package is generated:
	cur      *target
	goImport map[string]string // Go path -> alias in bind_N.go
	dovyUses map[string]bool   // other binding packages its Dovy text uses
	unbound  [][2]string
	symbolOf map[*fn]string
	// The exported type names of the package.
	typeNames map[string]bool
}

// ------------------------------------------------------------ types

// What a Go type is on each side, and how a value crosses.
type kind int

const (
	kScalar  kind = iota // numbers, Bool, Char
	kString              // string
	kBytes               // []byte
	kList                // []T of scalars or strings
	kHandles             // []T of handles
	kHandle              // a Go value Dovy holds by a handle
	kMap                 // map[K]V of scalars or strings
	kFunc                // a Go func parameter: a Dovy function Go calls
	kChan                // a directional Go channel: a Dovy `Channel<T>`
	kUnit                // struct{}, as the element of a channel
)

type conv struct {
	k      kind
	gotype string // the Go type, as bind_N.go writes it
	dovy   string // the Dovy type
	// Scalars: the C type of the bridge parameter, and the Dovy type the
	// slot is read as.
	ctype  string
	slotTy string
	isBool bool
	isRune bool
	// Handles: the Go type the handle holds, whether a parameter
	// dereferences it (a named value type held as a pointer), whether a
	// result takes the address of a copy, and whether it may be nil.
	held     string
	deref    bool
	addrOf   bool
	nullable bool
	class    string // the Dovy class (or golang.GoValue)
	// Lists and maps: their elements.
	elem *conv
	key  *conv
	// A []byte parameter: `inout Bytes`, so that what Go writes into the
	// slice reaches the caller's bytes.
	inout bool
	// Funcs: the parameters and results of the Go function type, and
	// whether its last result is an error.
	fparams  []*conv
	fresults []*conv
	ferr     bool
	// Channels: whether Go sends on it (Dovy receives), else Go receives.
	goSends bool
}

func (g *gen) qual(p *types.Package) string {
	if p == nil {
		return ""
	}
	if a, ok := g.goImport[p.Path()]; ok {
		return a
	}
	a := fmt.Sprintf("p%d_", len(g.goImport))
	g.goImport[p.Path()] = a
	return a
}

func (g *gen) goType(t types.Type) string {
	return types.TypeString(t, g.qual)
}

var scalars = map[types.BasicKind][3]string{
	// Go kind: C type, Dovy type, slot type
	types.Int:     {"int64_t", "Int", "i64"},
	types.Int8:    {"int8_t", "i8", "i8"},
	types.Int16:   {"int16_t", "i16", "i16"},
	types.Int32:   {"int32_t", "i32", "i32"},
	types.Int64:   {"int64_t", "Int", "i64"},
	types.Uint:    {"uint64_t", "u64", "u64"},
	types.Uint8:   {"uint8_t", "u8", "u8"},
	types.Uint16:  {"uint16_t", "u16", "u16"},
	types.Uint32:  {"uint32_t", "u32", "u32"},
	types.Uint64:  {"uint64_t", "u64", "u64"},
	types.Uintptr: {"uintptr_t", "u64", "u64"},
	types.Float32: {"float", "f32", "f32"},
	types.Float64: {"double", "f64", "f64"},
}

// How `t` crosses, or why it cannot.
func (g *gen) conv(t types.Type) (*conv, string) {
	gt := g.goType(t)
	switch u := t.Underlying().(type) {
	case *types.Basic:
		switch {
		case u.Kind() == types.Bool:
			return &conv{k: kScalar, gotype: gt, dovy: "Bool", ctype: "bool", slotTy: "i64", isBool: true}, ""
		case u.Kind() == types.String:
			return &conv{k: kString, gotype: gt, dovy: "String"}, ""
		case u.Name() == "rune" || (u.Kind() == types.Int32 && isRune(t)):
			return &conv{k: kScalar, gotype: gt, dovy: "Char", ctype: "int32_t", slotTy: "i32", isRune: true}, ""
		}
		if s, ok := scalars[u.Kind()]; ok {
			return &conv{k: kScalar, gotype: gt, dovy: s[1], ctype: s[0], slotTy: s[2]}, ""
		}
		if u.Kind() == types.UnsafePointer {
			return g.handle(t, gt, true), ""
		}
		return nil, "the Go type `" + gt + "`"
	case *types.Slice:
		if b, ok := u.Elem().Underlying().(*types.Basic); ok && b.Kind() == types.Uint8 && !isNamed(u.Elem()) {
			return &conv{k: kBytes, gotype: gt, dovy: "Bytes"}, ""
		}
		e, why := g.conv(u.Elem())
		if why != "" {
			return nil, why
		}
		switch e.k {
		case kScalar, kString:
			return &conv{k: kList, gotype: gt, dovy: "List<" + e.dovy + ">", elem: e}, ""
		case kHandle:
			return &conv{k: kHandles, gotype: gt, dovy: "List<" + e.dovy + ">", elem: e}, ""
		}
		return g.handle(t, gt, true), ""
	case *types.Map:
		k, why1 := g.conv(u.Key())
		v, why2 := g.conv(u.Elem())
		if why1 == "" && why2 == "" && (k.k == kScalar || k.k == kString) && (v.k == kScalar || v.k == kString) && !k.isBool {
			return &conv{k: kMap, gotype: gt, dovy: "Map<" + k.dovy + ", " + v.dovy + ">", key: k, elem: v}, ""
		}
		return g.handle(t, gt, true), ""
	case *types.Signature:
		if u.TypeParams().Len() > 0 {
			return nil, "a generic Go function type"
		}
		return g.handle(t, gt, true), ""
	case *types.Struct, *types.Interface, *types.Pointer, *types.Chan, *types.Array:
		if named, ok := t.(*types.Named); ok && named.TypeArgs().Len() > 0 {
			return nil, "the instantiated generic Go type `" + gt + "`"
		}
		if p, ok := u.(*types.Pointer); ok {
			if named, ok := p.Elem().(*types.Named); ok && named.TypeArgs().Len() == 0 {
				if _, isIface := named.Underlying().(*types.Interface); !isIface {
					c := g.handle(p.Elem(), g.goType(p.Elem()), true)
					c.gotype = gt
					c.deref = false
					c.addrOf = false
					return c, ""
				}
			}
		}
		return g.handle(t, gt, false), ""
	}
	return nil, "the Go type `" + gt + "`"
}

func isRune(t types.Type) bool {
	if a, ok := t.(*types.Alias); ok {
		return a.Obj().Name() == "rune" && a.Obj().Pkg() == nil
	}
	return false
}

func isNamed(t types.Type) bool {
	_, ok := types.Unalias(t).(*types.Named)
	return ok
}

// A handle to a Go value of type `t`: the class of its named type when its
// package is bound, else `golang.GoValue`. A named type that is not an
// interface is held as a pointer, so that its methods with pointer
// receivers can be called and its fields changed.
func (g *gen) handle(t types.Type, gt string, nullable bool) *conv {
	c := &conv{k: kHandle, gotype: gt, held: gt, nullable: nullable, class: "golang.GoValue"}
	named, ok := types.Unalias(t).(*types.Named)
	if !ok {
		if _, isIface := t.Underlying().(*types.Interface); isIface {
			c.nullable = true
		}
		c.dovy = optional(c.class, c.nullable)
		return c
	}
	_, isIface := named.Underlying().(*types.Interface)
	if isIface {
		c.nullable = true
	} else {
		c.held = "*" + gt
		c.deref = true
		c.addrOf = true
	}
	if obj := named.Obj(); obj.Pkg() != nil && obj.Exported() {
		if d, ok := g.bound[obj.Pkg().Path()]; ok && named.TypeParams().Len() == 0 {
			if d == g.cur.dovy {
				c.class = obj.Name()
			} else {
				c.class = d + "." + obj.Name()
				g.dovyUses[d] = true
			}
		}
	}
	if obj := named.Obj(); obj.Pkg() == nil && obj.Name() == "error" {
		c.nullable = true
	}
	c.dovy = optional(c.class, c.nullable)
	return c
}

func optional(t string, nullable bool) string {
	if nullable {
		return t + "?"
	}
	return t
}

// How a parameter of type `t` crosses: as `conv` does, except that a
// []byte is `inout Bytes`, a func is a Dovy function and a directional
// channel a Dovy channel.
func (g *gen) paramConv(t types.Type, variadic bool) (*conv, string) {
	if !variadic {
		if c := g.funcConv(t); c != nil {
			return c, ""
		}
		if ch, ok := t.Underlying().(*types.Chan); ok && ch.Dir() != types.SendRecv {
			if c := g.chanConv(t, ch, ch.Dir() == types.SendOnly); c != nil {
				return c, ""
			}
		}
	}
	c, why := g.conv(t)
	if why == "" && c.k == kBytes && !variadic {
		cp := *c
		cp.inout = true
		return &cp, ""
	}
	return c, why
}

// How a result of type `t` crosses: as `conv` does, except that a
// directional channel is a Dovy channel.
func (g *gen) resultConv(t types.Type) (*conv, string) {
	if ch, ok := t.Underlying().(*types.Chan); ok && ch.Dir() != types.SendRecv {
		if c := g.chanConv(t, ch, ch.Dir() == types.RecvOnly); c != nil {
			return c, ""
		}
	}
	return g.conv(t)
}

// What may cross into and out of a Dovy function Go calls, or move on a
// channel: numbers, Bool, Char, String, Bytes and handles.
func simple(c *conv) bool {
	return c != nil && (c.k == kScalar || c.k == kString || c.k == kBytes || c.k == kHandle)
}

// A Go func type as a Dovy function type, or nil when it does not cross:
// a generic or variadic one, or one whose parameters or results are not
// simple. The Dovy function is `shared`: Go may call it from any goroutine.
func (g *gen) funcConv(t types.Type) *conv {
	sig, ok := t.Underlying().(*types.Signature)
	if !ok || sig.TypeParams().Len() > 0 || sig.Variadic() {
		return nil
	}
	c := &conv{k: kFunc, gotype: g.goType(t)}
	var ps []string
	for i := 0; i < sig.Params().Len(); i++ {
		pc, why := g.conv(sig.Params().At(i).Type())
		if why != "" || !simple(pc) {
			return nil
		}
		c.fparams = append(c.fparams, pc)
		ps = append(ps, pc.dovy)
	}
	rs := sig.Results()
	for i := 0; i < rs.Len(); i++ {
		rt := rs.At(i).Type()
		if i == rs.Len()-1 && isError(rt) {
			c.ferr = true
			continue
		}
		rc, why := g.conv(rt)
		if why != "" || !simple(rc) {
			return nil
		}
		c.fresults = append(c.fresults, rc)
	}
	if len(c.fresults) > 4 {
		return nil
	}
	ret := "Unit"
	switch len(c.fresults) {
	case 0:
	case 1:
		ret = c.fresults[0].dovy
	default:
		var ts []string
		for _, r := range c.fresults {
			ts = append(ts, r.dovy)
		}
		ret = "(" + strings.Join(ts, ", ") + ")"
	}
	if c.ferr {
		ret = "Result<" + ret + ", golang.GoError>"
	}
	c.dovy = "shared (" + strings.Join(ps, ", ") + ") -> " + ret
	return c
}

// A directional channel as a Dovy `Channel<T>`, or nil when its elements
// cannot be shared between fibers: numbers, Bool, Char, String, Bytes and
// struct{} (Unit) can.
func (g *gen) chanConv(t types.Type, ch *types.Chan, goSends bool) *conv {
	var e *conv
	if st, ok := ch.Elem().Underlying().(*types.Struct); ok && st.NumFields() == 0 {
		e = &conv{k: kUnit, gotype: g.goType(ch.Elem()), dovy: "Unit"}
	} else {
		ec, why := g.conv(ch.Elem())
		if why != "" || !(ec.k == kScalar || ec.k == kString || ec.k == kBytes) {
			return nil
		}
		e = ec
	}
	return &conv{k: kChan, gotype: g.goType(t), dovy: "Channel<" + e.dovy + ">", elem: e, goSends: goSends}
}

// ------------------------------------------------------------ generation

type param struct {
	name  string // the Dovy name
	c     *conv
	ctx   bool // a context.Context, given context.Background()
	slice bool // the variadic parameter
}

type fn struct {
	goName  string // how the Go code calls it: `p0.F`, `recv.M`
	dovy    string // the Dovy name
	doc     string
	recv    *conv // a method's receiver
	params  []param
	results []*conv
	err     bool // the last Go result is an error
	static  bool // a class's static function
	// For fields: `get` or `set`, and the field.
	field string
}

func (g *gen) generate(index int, t *target) (string, string) {
	g.cur = t
	g.goImport = map[string]string{}
	g.dovyUses = map[string]bool{}
	g.unbound = nil
	scope := t.pkg.Scope()
	names := scope.Names()
	sort.Strings(names)
	g.typeNames = map[string]bool{}
	for _, name := range names {
		// Classes only: a named basic type is a type alias, which a
		// member's name does not hide.
		if tn, ok := scope.Lookup(name).(*types.TypeName); ok && !tn.IsAlias() {
			if _, basic := tn.Type().Underlying().(*types.Basic); !basic {
				g.typeNames[name] = true
			}
		}
	}
	var funcs []*fn
	var consts []string
	var aliases []string
	type class struct {
		name, doc string
		iface     bool
		members   []*fn
	}
	var classes []*class
	for _, name := range names {
		obj := scope.Lookup(name)
		if !obj.Exported() {
			continue
		}
		switch o := obj.(type) {
		case *types.Func:
			if f, why := g.function(o, nil, name); why != "" {
				g.unbound = append(g.unbound, [2]string{name, why})
			} else {
				funcs = append(funcs, f)
			}
		case *types.Const:
			if text, why := g.constant(o); why != "" {
				g.unbound = append(g.unbound, [2]string{name, why})
			} else {
				consts = append(consts, text)
			}
		case *types.Var:
			// A package variable is read by a function of its name.
			c, why := g.conv(o.Type())
			if why != "" {
				g.unbound = append(g.unbound, [2]string{name, why})
				continue
			}
			doc := t.docs[name]
			if doc == "" {
				doc = "The package variable `" + t.pkg.Name() + "." + name + "`, as it is now."
			}
			funcs = append(funcs, &fn{goName: g.qual(t.pkg) + "." + name, dovy: name, doc: doc, results: []*conv{c}, field: "var"})
		case *types.TypeName:
			if o.IsAlias() {
				g.unbound = append(g.unbound, [2]string{name, "a type alias (use the type it names)"})
				continue
			}
			named, _ := o.Type().(*types.Named)
			if named == nil {
				continue
			}
			if named.TypeParams().Len() > 0 {
				g.unbound = append(g.unbound, [2]string{name, "a generic Go type"})
				continue
			}
			if b, ok := named.Underlying().(*types.Basic); ok {
				c, why := g.conv(named)
				if why != "" {
					g.unbound = append(g.unbound, [2]string{name, why})
					continue
				}
				_ = b
				aliases = append(aliases, fmt.Sprintf("%spub type %s = %s\n", g.docComment(t.docs[name], ""), name, c.dovy))
				// Its methods are functions named Type_Method.
				ms := types.NewMethodSet(named)
				for i := 0; i < ms.Len(); i++ {
					m := ms.At(i).Obj().(*types.Func)
					if !m.Exported() {
						continue
					}
					if f, why := g.function(m, nil, name+"_"+m.Name()); why != "" {
						g.unbound = append(g.unbound, [2]string{name + "." + m.Name(), why})
					} else {
						// A method expression: the receiver is the first argument.
						f.goName = g.qual(t.pkg) + "." + name + "." + m.Name()
						f.params = append([]param{{name: "self_", c: c}}, f.params...)
						f.doc = t.docs[name+"."+m.Name()]
						funcs = append(funcs, f)
					}
				}
				continue
			}
			recv := g.handle(named, g.goType(named), false)
			_, iface := named.Underlying().(*types.Interface)
			cl := &class{name: name, doc: t.docs[name], iface: iface}
			var ms *types.MethodSet
			if iface {
				ms = types.NewMethodSet(named)
			} else {
				ms = types.NewMethodSet(types.NewPointer(named))
			}
			for i := 0; i < ms.Len(); i++ {
				m := ms.At(i).Obj().(*types.Func)
				if !m.Exported() {
					continue
				}
				if f, why := g.function(m, recv, g.memberName(m.Name())); why != "" {
					g.unbound = append(g.unbound, [2]string{name + "." + m.Name(), why})
				} else {
					f.doc = t.docs[name+"."+m.Name()]
					cl.members = append(cl.members, f)
				}
			}
			if st, ok := named.Underlying().(*types.Struct); ok {
				cl.members = append(cl.members, &fn{dovy: "zero", static: true, doc: "The zero value of `" + t.pkg.Name() + "." + name + "`.", recv: recv, field: "zero"})
				for i := 0; i < st.NumFields(); i++ {
					fl := st.Field(i)
					if !fl.Exported() || fl.Embedded() {
						continue
					}
					c, why := g.conv(fl.Type())
					if why != "" {
						g.unbound = append(g.unbound, [2]string{name + "." + fl.Name(), why})
						continue
					}
					d := t.docs[name+"."+fl.Name()]
					cl.members = append(cl.members,
						&fn{goName: fl.Name(), dovy: g.memberName(fl.Name()), doc: d, recv: recv, results: []*conv{c}, field: "get"},
						&fn{goName: fl.Name(), dovy: "set" + fl.Name(), doc: "Set `" + fl.Name() + "`.", recv: recv, params: []param{{name: "value", c: c}}, field: "set"})
				}
			}
			classes = append(classes, cl)
		}
	}

	// The Go side.
	var gb strings.Builder
	sym := func(name string) string {
		base := "dovygo_" + cIdent(t.dovy) + "_" + cIdent(name)
		s := base
		for n := 2; g.symbols[s]; n++ {
			s = fmt.Sprintf("%s_%d", base, n)
		}
		g.symbols[s] = true
		return s
	}
	var dovyForeign strings.Builder
	var dovyBody strings.Builder
	emit := func(f *fn, owner string) {
		s := sym(strings.TrimPrefix(owner+"_"+f.dovy, "_"))
		g.emitGo(&gb, s, f)
		g.emitDovy(&dovyForeign, &dovyBody, s, f, owner)
	}
	for _, f := range funcs {
		emit(f, "")
	}
	var classText []string
	for _, cl := range classes {
		dovyBody.Reset()
		for _, m := range cl.members {
			emit(m, cl.name)
		}
		var b strings.Builder
		b.WriteString(g.docComment(cl.doc, ""))
		fmt.Fprintf(&b, "pub class %s(handle: Int) : GoValue(handle) {\n", cl.name)
		fmt.Fprintf(&b, "    override fun show(): String = golang.showOf(handle)\n")
		b.WriteString(dovyBody.String())
		b.WriteString("}\n")
		classText = append(classText, b.String())
	}
	funcText := ""
	{
		dovyBody.Reset()
		for _, f := range funcs {
			g.emitDovyBody(&dovyBody, f, g.symbolOf[f], "")
		}
		funcText = dovyBody.String()
	}

	var goFile strings.Builder
	goFile.WriteString("// Generated by " + generatorVersion + " for `import go \"" + t.path + "\"`. Do not edit.\n\npackage main\n\n")
	goFile.WriteString("/*\n#include <stdint.h>\n#include <stdbool.h>\n*/\nimport \"C\"\n\n")
	paths := make([]string, 0, len(g.goImport))
	for p := range g.goImport {
		paths = append(paths, p)
	}
	sort.Strings(paths)
	goFile.WriteString("import (\n\t\"context\"\n\t\"unsafe\"\n")
	for _, p := range paths {
		if strings.Contains(gb.String(), g.goImport[p]+".") {
			fmt.Fprintf(&goFile, "\t%s %q\n", g.goImport[p], p)
		}
	}
	goFile.WriteString(")\n\nvar _ = context.Background\nvar _ unsafe.Pointer\n")
	goFile.WriteString(gb.String())

	var d strings.Builder
	d.WriteString("// Generated by " + generatorVersion + ": the Go package \"" + t.path + "\" (`import go`, chapter 15.11).\n")
	d.WriteString("// Do not edit: it is made again when the package or its version changes.\n")
	if text := strings.TrimSpace(t.docs[""]); text != "" {
		d.WriteString("//\n")
		for _, l := range strings.Split(text, "\n") {
			d.WriteString(strings.TrimRight("// "+l, " ") + "\n")
		}
	}
	d.WriteString("\nimport golang\nimport golang.{GoValue}\n")
	uses := make([]string, 0, len(g.dovyUses))
	for u := range g.dovyUses {
		uses = append(uses, u)
	}
	sort.Strings(uses)
	for _, u := range uses {
		d.WriteString("import " + u + "\n")
	}
	d.WriteString("\n")
	for _, a := range aliases {
		d.WriteString(a + "\n")
	}
	for _, c := range consts {
		d.WriteString(c + "\n")
	}
	d.WriteString(funcText)
	for _, c := range classText {
		d.WriteString("\n" + c)
	}
	d.WriteString("\n// --- The bridge: C functions of the Go archive ---\n\n")
	d.WriteString(dovyForeign.String())
	if len(g.unbound) > 0 {
		d.WriteString("\n// Not bound yet:\n")
		for _, u := range g.unbound {
			d.WriteString("// - `" + u[0] + "`: " + u[1] + "\n")
		}
	}
	return goFile.String(), d.String()
}

// A member's Dovy name: the Go name, but not one that would hide, in the
// class, the `Ok` and `Err` the bodies build results with, or a class of
// the package (a field `UUID` of a `NullUUID`): those end with `_`.
func (g *gen) memberName(name string) string {
	if name == "Ok" || name == "Err" || name == "GoValue" || g.typeNames[name] {
		return name + "_"
	}
	return name
}

func cIdent(s string) string {
	var b strings.Builder
	for _, r := range s {
		if r < 128 && (r == '_' || r >= '0' && r <= '9' || r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z') {
			b.WriteRune(r)
		} else {
			b.WriteByte('_')
		}
	}
	return b.String()
}

var dovyKeywords = map[string]bool{}

func init() {
	for _, k := range strings.Fields(`and as assert async await break class const continue else enum extend false for fun if import in inout is let match mut not null or override internal protected pub return self static super then trait true unsafe var weak where while value type shared open by use get set init lazy test bench comptime annotation on select after from seq blocking dyn read any some golang c handle`) {
		dovyKeywords[k] = true
	}
}

// A function or method, or why it cannot be bound.
func (g *gen) function(o *types.Func, recv *conv, dovyName string) (*fn, string) {
	sig := o.Type().(*types.Signature)
	if sig.TypeParams().Len() > 0 || (sig.Recv() != nil && sig.RecvTypeParams().Len() > 0) {
		return nil, "a generic Go function"
	}
	f := &fn{goName: o.Name(), dovy: dovyName, doc: g.cur.docs[o.Name()], recv: recv}
	if recv == nil {
		f.goName = g.qual(o.Pkg()) + "." + o.Name()
	}
	used := map[string]bool{}
	ps := sig.Params()
	for i := 0; i < ps.Len(); i++ {
		v := ps.At(i)
		pt := v.Type()
		variadic := sig.Variadic() && i == ps.Len()-1
		if i == 0 && !variadic && isContext(pt) {
			f.params = append(f.params, param{ctx: true})
			continue
		}
		c, why := g.paramConv(pt, variadic)
		if why != "" {
			return nil, "parameter `" + v.Name() + "`: " + why
		}
		name := v.Name()
		if name == "" || name == "_" {
			name = fmt.Sprintf("a%d", i)
		}
		if dovyKeywords[name] || strings.HasPrefix(name, "go") {
			name += "_"
		}
		for used[name] {
			name += "_"
		}
		used[name] = true
		f.params = append(f.params, param{name: name, c: c, slice: variadic})
	}
	rs := sig.Results()
	for i := 0; i < rs.Len(); i++ {
		rt := rs.At(i).Type()
		if i == rs.Len()-1 && isError(rt) {
			f.err = true
			continue
		}
		c, why := g.resultConv(rt)
		if why != "" {
			return nil, "result: " + why
		}
		f.results = append(f.results, c)
	}
	if len(f.results) > 8 {
		return nil, "more than 8 results"
	}
	return f, ""
}

func isError(t types.Type) bool {
	n, ok := t.(*types.Named)
	return ok && n.Obj().Pkg() == nil && n.Obj().Name() == "error"
}

func isContext(t types.Type) bool {
	n, ok := types.Unalias(t).(*types.Named)
	return ok && n.Obj().Pkg() != nil && n.Obj().Pkg().Path() == "context" && n.Obj().Name() == "Context"
}

// ------------------------------------------------------------ the Go side

// The C parameters of `p`.
func cParams(p param) []string {
	n := p.name
	switch p.c.k {
	case kScalar:
		return []string{n + " C." + p.c.ctype}
	case kString:
		return []string{n + "_p *C.char", n + "_n C.int64_t"}
	case kBytes:
		return []string{n + "_p *C.uint8_t", n + "_n C.int64_t"}
	case kList, kHandles:
		return []string{n + "_p *C.int64_t", n + "_n C.int64_t"}
	case kMap:
		return []string{n + "_k *C.int64_t", n + "_v *C.int64_t", n + "_n C.int64_t"}
	case kChan:
		return []string{n + " C.int64_t", n + "_cap C.int64_t"}
	}
	return []string{n + " C.int64_t"}
}

// Go statements before the call for parameter `p`, the argument, and Go
// statements after it.
func (g *gen) goParam(p param) (string, string, string) {
	n := p.name
	switch {
	case p.c.k == kBytes && p.c.inout:
		// Go gets a copy it may keep; what it wrote by the end of the
		// call is copied back into the caller's bytes.
		return fmt.Sprintf("\tb_%s := %s(dovyBytes(%s_p, %s_n))\n", n, p.c.gotype, n, n), "b_" + n,
			fmt.Sprintf("\tdovyBytesBack(%s_p, %s_n, b_%s)\n", n, n, n)
	case p.c.k == kFunc:
		return fmt.Sprintf("\tf_%s := %s\n", n, goFunc(p.c, "int64("+n+")")), "f_" + n, ""
	case p.c.k == kChan && p.c.goSends:
		return fmt.Sprintf("\tc_%s := make(%s, int(%s_cap))\n\tdovyPumpIn(c_%s, int64(%s), %d, %s)\n", n, chanOf(p.c), n, n, n, max(1, slots(p.c.elem)), chanPut(p.c.elem)),
			"c_" + n, ""
	case p.c.k == kChan:
		return fmt.Sprintf("\tc_%s := dovyPumpOut(int64(%s), int(%s_cap), %s)\n", n, n, n, chanGet(p.c.elem)), "c_" + n, ""
	}
	e := goIn(p.c, n)
	if p.slice {
		e += "..."
	}
	return "", e, ""
}

// The bidirectional Go channel type of a channel's elements.
func chanOf(c *conv) string {
	return "chan " + c.elem.gotype
}

// A Go function writing a channel's element `v` into slots `s` for Dovy.
func chanPut(e *conv) string {
	return "func(s []int64, v " + e.gotype + ") { " + goOut(e, "v", 0) + " }"
}

// A Go function reading a channel's element Dovy wrote into slots `r`.
func chanGet(e *conv) string {
	return "func(r []int64) " + e.gotype + " { return " + goTake(e, "r", 0) + " }"
}

// A Go func value calling the Dovy function registered as `id`.
func goFunc(c *conv, id string) string {
	var b strings.Builder
	var ps, rs []string
	for i, p := range c.fparams {
		ps = append(ps, fmt.Sprintf("x%d %s", i, p.gotype))
	}
	for i, r := range c.fresults {
		rs = append(rs, fmt.Sprintf("o%d %s", i, r.gotype))
	}
	if c.ferr {
		rs = append(rs, "oerr error")
	}
	argSlots := 0
	for _, p := range c.fparams {
		argSlots += slots(p)
	}
	resSlots := 0
	for _, r := range c.fresults {
		resSlots += slots(r)
	}
	fmt.Fprintf(&b, "func() %s {\n\t\tf := dovyFuncOf(%s)\n\t\treturn func(%s) (%s) {\n", c.gotype, id, strings.Join(ps, ", "), strings.Join(rs, ", "))
	fmt.Fprintf(&b, "\t\t\ts := make([]int64, %d)\n\t\t\tr := make([]int64, %d)\n", max(1, argSlots), max(5, resSlots))
	slot := 0
	for i, p := range c.fparams {
		fmt.Fprintf(&b, "\t\t\t%s\n", goOut(p, fmt.Sprintf("x%d", i), slot))
		slot += slots(p)
	}
	if c.ferr {
		b.WriteString("\t\t\tif f.call(0, s, r) == 1 {\n\t\t\t\toerr = dovyTakeError(r)\n\t\t\t\treturn\n\t\t\t}\n")
	} else {
		b.WriteString("\t\t\tf.call(0, s, r)\n")
	}
	slot = 0
	for i, r := range c.fresults {
		fmt.Fprintf(&b, "\t\t\to%d = %s\n", i, goTake(r, "r", slot))
		slot += slots(r)
	}
	b.WriteString("\t\t\treturn\n\t\t}\n\t}()")
	return b.String()
}

// A Go expression reading a value of `c` that Dovy wrote at slot `i` of
// `sv`, taking what Dovy allocated for it.
func goTake(c *conv, sv string, i int) string {
	switch c.k {
	case kScalar:
		if c.isBool {
			return fmt.Sprintf("%s(%s[%d] != 0)", c.gotype, sv, i)
		}
		if c.isRune {
			return fmt.Sprintf("%s(*(*int32)(unsafe.Pointer(&%s[%d])))", c.gotype, sv, i)
		}
		return fmt.Sprintf("*(*%s)(unsafe.Pointer(&%s[%d]))", c.gotype, sv, i)
	case kString:
		return fmt.Sprintf("%s(dovyTakeString(%s, %d))", c.gotype, sv, i)
	case kBytes:
		return fmt.Sprintf("%s(dovyTakeBytes(%s, %d))", c.gotype, sv, i)
	case kUnit:
		return c.gotype + "{}"
	}
	if c.deref {
		return fmt.Sprintf("*dovyTake[%s](%s[%d], false)", c.held, sv, i)
	}
	return fmt.Sprintf("dovyTake[%s](%s[%d], true)", c.held, sv, i)
}

// A Go expression for the value of `c` read from C parameters named `n`.
func goIn(c *conv, n string) string {
	switch c.k {
	case kScalar:
		if c.isBool {
			return c.gotype + "(bool(" + n + "))"
		}
		return c.gotype + "(" + n + ")"
	case kString:
		return c.gotype + "(dovyString(" + n + "_p, " + n + "_n))"
	case kBytes:
		return c.gotype + "(dovyBytes(" + n + "_p, " + n + "_n))"
	case kList:
		if c.elem.k == kString {
			return "dovyStrings[" + c.elem.gotype + "](" + n + "_p, " + n + "_n)"
		}
		if c.elem.isBool {
			return "dovyBools[" + c.elem.gotype + "](" + n + "_p, " + n + "_n)"
		}
		return "dovyScalars[" + c.elem.gotype + "](" + n + "_p, " + n + "_n)"
	case kHandles:
		return "dovyHandleList[" + c.elem.gotype + "](" + n + "_p, " + n + "_n, func(h int64) " + c.elem.gotype + " { return " + goHandleIn(c.elem, "h") + " })"
	case kMap:
		return "dovyMap[" + c.gotype + "](" + n + "_k, " + n + "_v, " + n + "_n, " + slotReader(c.key) + ", " + slotReader(c.elem) + ")"
	}
	return goHandleIn(c, "int64("+n+")")
}

func goHandleIn(c *conv, h string) string {
	if c.deref {
		return "*dovyGet[" + c.held + "](" + h + ", false)"
	}
	return "dovyGet[" + c.held + "](" + h + ", true)"
}

// A Go function reading an element of a map's keys or values.
func slotReader(c *conv) string {
	if c.k == kString {
		return "func(s []int64, i int) " + c.gotype + " { return " + c.gotype + "(dovyStringAt(s, i)) }"
	}
	if c.isBool {
		return "func(s []int64, i int) " + c.gotype + " { return s[i] != 0 }"
	}
	return "func(s []int64, i int) " + c.gotype + " { return *(*" + c.gotype + ")(unsafe.Pointer(&s[i])) }"
}

// How many slots a result of `c` takes.
func slots(c *conv) int {
	switch c.k {
	case kString, kBytes, kList, kHandles:
		return 2
	case kMap:
		return 3
	case kChan, kUnit:
		// A channel result is made by Dovy before the call.
		return 0
	}
	return 1
}

// A Go statement writing `v`, a value of `c`, at slot `i`.
func goOut(c *conv, v string, i int) string {
	switch c.k {
	case kScalar:
		if c.isBool {
			return fmt.Sprintf("if %s { s[%d] = 1 }", v, i)
		}
		if c.isRune {
			return fmt.Sprintf("*(*int32)(unsafe.Pointer(&s[%d])) = int32(dovyRune(rune(%s)))", i, v)
		}
		return fmt.Sprintf("*(*%s)(unsafe.Pointer(&s[%d])) = %s", c.gotype, i, v)
	case kString:
		return fmt.Sprintf("dovyPutString(s, %d, string(%s))", i, v)
	case kBytes:
		return fmt.Sprintf("dovyPutBytes(s, %d, []byte(%s))", i, v)
	case kList:
		if c.elem.k == kString {
			return fmt.Sprintf("dovyPutStrings(s, %d, %s)", i, v)
		}
		if c.elem.isBool {
			return fmt.Sprintf("dovyPutBools(s, %d, %s)", i, v)
		}
		return fmt.Sprintf("dovyPutScalars(s, %d, %s)", i, v)
	case kHandles:
		return fmt.Sprintf("dovyPutHandles(s, %d, %s, func(x %s) int64 { return %s })", i, v, c.elem.gotype, goHandleOut(c.elem, "x"))
	case kMap:
		return fmt.Sprintf("dovyPutMap(s, %d, %s, %s, %s)", i, v, slotWriter(c.key), slotWriter(c.elem))
	case kUnit:
		return "_ = " + v
	}
	return fmt.Sprintf("s[%d] = %s", i, goHandleOut(c, v))
}

func goHandleOut(c *conv, v string) string {
	if c.addrOf {
		return "dovyNewCopy(" + v + ")"
	}
	return "dovyNew(" + v + ")"
}

func slotWriter(c *conv) string {
	if c.k == kString {
		return "func(s []int64, i int, x " + c.gotype + ") { dovyPutString(s, i, string(x)) }"
	}
	if c.isBool {
		return "func(s []int64, i int, x " + c.gotype + ") { if x { s[i] = 1 } }"
	}
	return "func(s []int64, i int, x " + c.gotype + ") { *(*" + c.gotype + ")(unsafe.Pointer(&s[i])) = x }"
}

func resultSlots(f *fn) int {
	n := 0
	for _, r := range f.results {
		n += slots(r)
	}
	if n < 5 {
		n = 5
	}
	return n
}

func (g *gen) emitGo(b *strings.Builder, sym string, f *fn) {
	var ps []string
	if f.recv != nil && !f.static {
		ps = append(ps, "self C.int64_t")
	}
	// Go names its parameters `a_NAME`, apart from the locals below.
	params := make([]param, len(f.params))
	for i, p := range f.params {
		p.name = "a_" + p.name
		params[i] = p
	}
	for _, p := range params {
		if !p.ctx {
			ps = append(ps, cParams(p)...)
		}
	}
	// A channel result: the Dovy channel's number, registered before the call.
	for i, r := range f.results {
		if r.k == kChan {
			ps = append(ps, fmt.Sprintf("rch%d C.int64_t", i))
		}
	}
	ps = append(ps, "ret *C.int64_t")
	fmt.Fprintf(b, "\n//export %s\nfunc %s(%s) (st C.int32_t) {\n", sym, sym, strings.Join(ps, ", "))
	fmt.Fprintf(b, "\ts := dovySlots(ret, %d)\n\tdefer dovyRecover(&st, s)\n", resultSlots(f))
	var args []string
	var post strings.Builder
	for _, p := range params {
		if p.ctx {
			args = append(args, "context.Background()")
			continue
		}
		pre, a, after := g.goParam(p)
		b.WriteString(pre)
		args = append(args, a)
		post.WriteString(after)
	}
	call := ""
	switch {
	case f.field == "zero":
		call = "new(" + strings.TrimPrefix(f.recv.held, "*") + ")"
	case f.recv != nil:
		recv := goHandleIn(&conv{held: f.recv.held, k: kHandle}, "int64(self)")
		if f.recv.deref {
			// A method set of a pointer: call through the pointer.
			recv = "dovyGet[" + f.recv.held + "](int64(self), false)"
		}
		switch f.field {
		case "get":
			call = recv + "." + f.goName
		case "set":
			fmt.Fprintf(b, "\t%s.%s = %s\n\treturn 0\n}\n", recv, f.goName, args[0])
			return
		default:
			call = recv + "." + f.goName + "(" + strings.Join(args, ", ") + ")"
		}
	case f.field == "var":
		call = f.goName
	default:
		call = f.goName + "(" + strings.Join(args, ", ") + ")"
	}
	var outs []string
	for i := range f.results {
		outs = append(outs, fmt.Sprintf("r%d", i))
	}
	if f.err {
		outs = append(outs, "err")
	}
	if f.field == "zero" {
		fmt.Fprintf(b, "\ts[0] = dovyNew(%s)\n\treturn 0\n}\n", call)
		return
	}
	if len(outs) == 0 {
		fmt.Fprintf(b, "\t%s\n", call)
	} else {
		fmt.Fprintf(b, "\t%s := %s\n", strings.Join(outs, ", "), call)
	}
	b.WriteString(post.String())
	if f.err {
		b.WriteString("\tif err != nil {\n\t\tdovyPutError(s, err)\n\t\treturn 1\n\t}\n")
	}
	slot := 0
	for i, r := range f.results {
		switch {
		case r.k == kChan && r.goSends:
			fmt.Fprintf(b, "\tdovyPumpIn(r%d, int64(rch%d), %d, %s)\n", i, i, max(1, slots(r.elem)), chanPut(r.elem))
		case r.k == kChan:
			fmt.Fprintf(b, "\tdovyPumpOutTo(r%d, int64(rch%d), %s)\n", i, i, chanGet(r.elem))
		default:
			fmt.Fprintf(b, "\t%s\n", goOut(r, fmt.Sprintf("r%d", i), slot))
		}
		slot += slots(r)
	}
	b.WriteString("\treturn 0\n}\n")
}

// ------------------------------------------------------------ the Dovy side

func (g *gen) docComment(text, indent string) string {
	text = strings.TrimSpace(text)
	if text == "" {
		return ""
	}
	var b strings.Builder
	for _, l := range strings.Split(text, "\n") {
		b.WriteString(strings.TrimRight(indent+"/// "+l, " ") + "\n")
	}
	return b.String()
}

// The Dovy types of the C parameters of `p`, for its `@Foreign` function.
func foreignParams(p param) []string {
	n := p.name
	switch p.c.k {
	case kScalar:
		t := p.c.dovy
		if p.c.isRune {
			t = "i32"
		}
		return []string{n + ": " + t}
	case kString:
		return []string{n + "P: c.Str", n + "N: Int"}
	case kBytes:
		return []string{n + "P: Ptr<u8>?", n + "N: Int"}
	case kList, kHandles:
		return []string{n + "P: Ptr<i64>", n + "N: Int"}
	case kMap:
		return []string{n + "K: Ptr<i64>", n + "V: Ptr<i64>", n + "N: Int"}
	case kChan:
		return []string{n + ": Int", n + "Cap: Int"}
	}
	return []string{n + ": Int"}
}

func (g *gen) emitDovy(foreign, body *strings.Builder, sym string, f *fn, owner string) {
	var ps []string
	if f.recv != nil && !f.static {
		ps = append(ps, "self_: Int")
	}
	for _, p := range f.params {
		if !p.ctx {
			ps = append(ps, foreignParams(p)...)
		}
	}
	for i, r := range f.results {
		if r.k == kChan {
			ps = append(ps, fmt.Sprintf("v%dId: Int", i))
		}
	}
	ps = append(ps, "ret: Ptr<i64>")
	fmt.Fprintf(foreign, "@Foreign\nunsafe fun %s(%s): i32\n", sym, strings.Join(ps, ", "))
	if g.symbolOf == nil {
		g.symbolOf = map[*fn]string{}
	}
	g.symbolOf[f] = sym
	if owner != "" {
		g.emitDovyBody(body, f, sym, owner)
	}
}

// The Dovy type a function returns.
func returnType(f *fn) string {
	t := "Unit"
	switch len(f.results) {
	case 0:
	case 1:
		t = f.results[0].dovy
	default:
		var ts []string
		for _, r := range f.results {
			ts = append(ts, r.dovy)
		}
		t = "(" + strings.Join(ts, ", ") + ")"
	}
	if f.err {
		return "Result<" + t + ", golang.GoError>"
	}
	return t
}

// Dovy statements reading a result of `c` at slot `i` into `v`.
func dovyOut(c *conv, v string, i int, ind string) string {
	return dovyOutOf(c, v, i, ind, "goSlots")
}

// Dovy statements reading a value of `c` that Go wrote at slot `i` of the
// slots `sv` into `v`, taking what Go allocated for it.
func dovyOutOf(c *conv, v string, i int, ind, sv string) string {
	return strings.ReplaceAll(dovyOutSlots(c, v, i, ind), "goSlots", sv)
}

func dovyOutSlots(c *conv, v string, i int, ind string) string {
	switch c.k {
	case kUnit:
		return fmt.Sprintf("%slet %s = ()\n", ind, v)
	case kScalar:
		if c.isBool {
			return fmt.Sprintf("%slet %s = goSlots.offset(%d).read() != 0\n", ind, v, i)
		}
		if c.isRune {
			return fmt.Sprintf("%slet %s = golang.charOf(goSlots.offset(%d).cast<i32>().read())\n", ind, v, i)
		}
		return fmt.Sprintf("%slet %s = goSlots.offset(%d).cast<%s>().read()\n", ind, v, i, c.slotTy)
	case kString:
		return fmt.Sprintf("%slet %s = golang.takeString(goSlots, %d)\n", ind, v, i)
	case kBytes:
		return fmt.Sprintf("%slet %s = golang.takeBytes(goSlots, %d)\n", ind, v, i)
	case kList:
		var b strings.Builder
		fmt.Fprintf(&b, "%svar %s: %s = []\n", ind, v, c.dovy)
		fmt.Fprintf(&b, "%slet %sP = goSlots.offset(%d).cast<Ptr<i64>?>().read()\n", ind, v, i)
		fmt.Fprintf(&b, "%sif %sP != null {\n", ind, v)
		fmt.Fprintf(&b, "%s    let %sN = goSlots.offset(%d).read()\n", ind, v, i+1)
		if c.elem.k == kString {
			fmt.Fprintf(&b, "%s    for j in 0..<%sN {\n%s        %s.add(golang.takeString(%sP, 2 * j))\n%s    }\n", ind, v, ind, v, v, ind)
		} else if c.elem.isBool {
			fmt.Fprintf(&b, "%s    for j in 0..<%sN {\n%s        %s.add(%sP.offset(j).read() != 0)\n%s    }\n", ind, v, ind, v, v, ind)
		} else if c.elem.isRune {
			fmt.Fprintf(&b, "%s    for j in 0..<%sN {\n%s        %s.add(golang.charOf(%sP.offset(j).cast<i32>().read()))\n%s    }\n", ind, v, ind, v, v, ind)
		} else {
			fmt.Fprintf(&b, "%s    for j in 0..<%sN {\n%s        %s.add(%sP.offset(j).cast<%s>().read())\n%s    }\n", ind, v, ind, v, v, c.elem.slotTy, ind)
		}
		fmt.Fprintf(&b, "%s    golang.freeSlots(%sP)\n%s}\n", ind, v, ind)
		return b.String()
	case kHandles:
		var b strings.Builder
		fmt.Fprintf(&b, "%svar %s: %s = []\n", ind, v, c.dovy)
		fmt.Fprintf(&b, "%slet %sP = goSlots.offset(%d).cast<Ptr<i64>?>().read()\n", ind, v, i)
		fmt.Fprintf(&b, "%sif %sP != null {\n", ind, v)
		fmt.Fprintf(&b, "%s    let %sN = goSlots.offset(%d).read()\n", ind, v, i+1)
		fmt.Fprintf(&b, "%s    for j in 0..<%sN {\n", ind, v)
		fmt.Fprintf(&b, "%s        let h = %sP.offset(j).read()\n", ind, v)
		if c.elem.nullable {
			fmt.Fprintf(&b, "%s        %s.add(if h == 0 { null } else { %s(h) })\n", ind, v, c.elem.class)
		} else {
			fmt.Fprintf(&b, "%s        %s.add(%s(h))\n", ind, v, c.elem.class)
		}
		fmt.Fprintf(&b, "%s    }\n%s    golang.freeSlots(%sP)\n%s}\n", ind, ind, v, ind)
		return b.String()
	case kMap:
		var b strings.Builder
		fmt.Fprintf(&b, "%svar %s: %s = [:]\n", ind, v, c.dovy)
		fmt.Fprintf(&b, "%slet %sK = goSlots.offset(%d).cast<Ptr<i64>?>().read()\n", ind, v, i)
		fmt.Fprintf(&b, "%slet %sV = goSlots.offset(%d).cast<Ptr<i64>?>().read()\n", ind, v, i+1)
		fmt.Fprintf(&b, "%sif %sK != null and %sV != null {\n", ind, v, v)
		fmt.Fprintf(&b, "%s    for j in 0..<goSlots.offset(%d).read() {\n", ind, i+2)
		fmt.Fprintf(&b, "%s        %s[%s] = %s\n", ind, v, mapElemRead(c.key, v+"K"), mapElemRead(c.elem, v+"V"))
		fmt.Fprintf(&b, "%s    }\n%s    golang.freeSlots(%sK)\n%s    golang.freeSlots(%sV)\n%s}\n", ind, ind, v, ind, v, ind)
		return b.String()
	}
	if c.nullable {
		return fmt.Sprintf("%slet %sH = goSlots.offset(%d).read()\n%slet %s: %s = if %sH == 0 { null } else { %s(%sH) }\n", ind, v, i, ind, v, c.dovy, v, c.class, v)
	}
	return fmt.Sprintf("%slet %s = %s(goSlots.offset(%d).read())\n", ind, v, c.class, i)
}

// Element j of a map's keys or values, at `p`: strings take two slots.
func mapElemRead(c *conv, p string) string {
	switch {
	case c.k == kString:
		return "golang.takeString(" + p + ", 2 * j)"
	case c.isBool:
		return p + ".offset(j).read() != 0"
	case c.isRune:
		return "golang.charOf(" + p + ".offset(j).cast<i32>().read())"
	}
	return p + ".offset(j).cast<" + c.slotTy + ">().read()"
}

// Dovy statements before the call for parameter `p`, its arguments, and
// the statements after it.
func dovyIn(p param, ind string) (string, []string, string) {
	n := p.name
	switch p.c.k {
	case kScalar:
		if p.c.isRune {
			return "", []string{"i32(" + n + ")"}, ""
		}
		return "", []string{n}, ""
	case kString:
		return "", []string{n + ".toC()", n + ".byteCount"}, ""
	case kBytes:
		if p.c.inout {
			// What Go wrote into the copy comes back into the caller's bytes.
			return fmt.Sprintf("%slet %sB = golang.bytesIn(%s)\n", ind, n, n), []string{n + "B", n + ".count"}, fmt.Sprintf("%s%s = golang.bytesBack(%sB, %s.count)\n", ind, n, n, n)
		}
		return fmt.Sprintf("%slet %sB = golang.bytesIn(%s)\n", ind, n, n), []string{n + "B", n + ".count"}, fmt.Sprintf("%sgolang.freeBytes(%sB)\n", ind, n)
	case kFunc:
		return dovyFuncAdapter(p.c, n, n+"Id", ind), []string{n + "Id"}, ""
	case kChan:
		return dovyChanAdapter(p.c, n, n+"Id", ind), []string{n + "Id", n + ".capacity"}, ""
	case kList, kHandles:
		per := 1
		if p.c.elem.k == kString {
			per = 2
		}
		var b strings.Builder
		fmt.Fprintf(&b, "%slet %sL = golang.slots(%d * %s.count + 1)\n", ind, n, per, n)
		fmt.Fprintf(&b, "%sfor j in 0..<%s.count {\n", ind, n)
		b.WriteString(elemWrite(p.c.elem, n+"L", n+"[j]", ind+"    "))
		fmt.Fprintf(&b, "%s}\n", ind)
		return b.String(), []string{n + "L", n + ".count"}, fmt.Sprintf("%sgolang.freeSlots(%sL)\n", ind, n)
	case kMap:
		kp := 1
		if p.c.key.k == kString {
			kp = 2
		}
		vp := 1
		if p.c.elem.k == kString {
			vp = 2
		}
		var b strings.Builder
		fmt.Fprintf(&b, "%slet %sK = golang.slots(%d * %s.count + 1)\n", ind, n, kp, n)
		fmt.Fprintf(&b, "%slet %sV = golang.slots(%d * %s.count + 1)\n", ind, n, vp, n)
		fmt.Fprintf(&b, "%svar %sJ = 0\n", ind, n)
		fmt.Fprintf(&b, "%sfor (k, v) in %s {\n", ind, n)
		b.WriteString(elemWriteAt(p.c.key, n+"K", "k", n+"J", ind+"    "))
		b.WriteString(elemWriteAt(p.c.elem, n+"V", "v", n+"J", ind+"    "))
		fmt.Fprintf(&b, "%s    %sJ += 1\n%s}\n", ind, n, ind)
		return b.String(), []string{n + "K", n + "V", n + ".count"}, fmt.Sprintf("%sgolang.freeSlots(%sK)\n%sgolang.freeSlots(%sV)\n", ind, n, ind, n)
	}
	if p.c.nullable {
		return "", []string{"(" + n + "?.handle ?? 0)"}, ""
	}
	return "", []string{n + ".handle"}, ""
}

// Dovy statements writing `v`, a value of `c`, at slot `i` of the slots
// `sv`, for Go to take.
func dovyPut(c *conv, sv string, i int, v, ind string) string {
	switch c.k {
	case kScalar:
		if c.isBool {
			return fmt.Sprintf("%s%s.offset(%d).write(if %s { 1 } else { 0 })\n", ind, sv, i, v)
		}
		if c.isRune {
			return fmt.Sprintf("%s%s.offset(%d).cast<i32>().write(i32(%s))\n", ind, sv, i, v)
		}
		return fmt.Sprintf("%s%s.offset(%d).cast<%s>().write(%s)\n", ind, sv, i, c.slotTy, v)
	case kString:
		return fmt.Sprintf("%sgolang.putString(%s, %d, %s)\n", ind, sv, i, v)
	case kBytes:
		return fmt.Sprintf("%sgolang.putBytes(%s, %d, %s)\n", ind, sv, i, v)
	case kUnit:
		return fmt.Sprintf("%s_ = %s\n", ind, v)
	}
	return fmt.Sprintf("%s%s.offset(%d).write(golang.handleFor(%s))\n", ind, sv, i, v)
}

// Dovy statements registering, as `id`, the function Go calls for the
// Dovy function `f`: it reads the arguments Go wrote, calls `f`, and
// writes its results, or its `Err`, for Go.
func dovyFuncAdapter(c *conv, f, id, ind string) string {
	var b strings.Builder
	in := ind + "    "
	fmt.Fprintf(&b, "%slet %s = golang.register({ goOp, goArgs, goRet -> unsafe {\n", ind, id)
	var args []string
	slot := 0
	for i, p := range c.fparams {
		a := fmt.Sprintf("goA%d", i)
		b.WriteString(dovyOutOf(p, a, slot, in, "goArgs"))
		args = append(args, a)
		slot += slots(p)
	}
	call := f + "(" + strings.Join(args, ", ") + ")"
	writes := func(ind2 string) string {
		var w strings.Builder
		slot := 0
		switch len(c.fresults) {
		case 0:
		case 1:
			w.WriteString(dovyPut(c.fresults[0], "goRet", 0, "goR", ind2))
		default:
			var vs []string
			for i := range c.fresults {
				vs = append(vs, fmt.Sprintf("goR%d", i))
			}
			fmt.Fprintf(&w, "%slet (%s) = goR\n", ind2, strings.Join(vs, ", "))
			for i, r := range c.fresults {
				w.WriteString(dovyPut(r, "goRet", slot, vs[i], ind2))
				slot += slots(r)
			}
		}
		return w.String()
	}
	switch {
	case c.ferr:
		pat := "Ok(goR)"
		if len(c.fresults) == 0 {
			pat = "Ok(_)"
		}
		fmt.Fprintf(&b, "%smatch %s {\n", in, call)
		fmt.Fprintf(&b, "%s    %s -> {\n%s%s        0\n%s    }\n", in, pat, writes(in+"        "), in, in)
		fmt.Fprintf(&b, "%s    Err(goE) -> {\n%s        golang.putError(goRet, goE)\n%s        1\n%s    }\n%s}\n", in, in, in, in, in)
	case len(c.fresults) == 0:
		fmt.Fprintf(&b, "%s%s\n%s0\n", in, call, in)
	default:
		fmt.Fprintf(&b, "%slet goR = %s\n%s%s0\n", in, call, writes(in), in)
	}
	fmt.Fprintf(&b, "%s} })\n", ind)
	return b.String()
}

// Dovy statements registering, as `id`, the end of the Dovy channel `ch`
// that a goroutine calls: to send what Go sent on its channel (and to
// close `ch` when Go closes it), or to receive what Go's channel gets.
func dovyChanAdapter(c *conv, ch, id, ind string) string {
	var b strings.Builder
	in := ind + "    "
	fmt.Fprintf(&b, "%slet %s = golang.register(channel = true, f = { goOp, goArgs, goRet -> unsafe {\n", ind, id)
	if c.goSends {
		fmt.Fprintf(&b, "%sif goOp == 2 {\n%s    %s.close()\n%s    return 0\n%s}\n", in, in, ch, in, in)
		b.WriteString(dovyOutOf(c.elem, "goV", 0, in, "goArgs"))
		fmt.Fprintf(&b, "%smatch catchFailure({ %s.send(goV) }) {\n%s    Ok(_) -> 0\n%s    Err(_) -> 1\n%s}\n", in, ch, in, in, in)
	} else {
		fmt.Fprintf(&b, "%sif goOp == 2 {\n%s    return 0\n%s}\n", in, in, in)
		fmt.Fprintf(&b, "%slet goV = %s.receive() ?? return 1\n", in, ch)
		b.WriteString(dovyPut(c.elem, "goRet", 0, "goV", in))
		fmt.Fprintf(&b, "%s0\n", in)
	}
	fmt.Fprintf(&b, "%s} })\n", ind)
	return b.String()
}

func elemWrite(c *conv, p, v, ind string) string {
	return elemWriteAt(c, p, v, "j", ind)
}

func elemWriteAt(c *conv, p, v, j, ind string) string {
	switch {
	case c.k == kString:
		return fmt.Sprintf("%s%s.offset(2 * %s).cast<c.Str>().write(%s.toC())\n%s%s.offset(2 * %s + 1).write(%s.byteCount)\n", ind, p, j, v, ind, p, j, v)
	case c.k == kHandle:
		if c.nullable {
			return fmt.Sprintf("%s%s.offset(%s).write(%s?.handle ?? 0)\n", ind, p, j, v)
		}
		return fmt.Sprintf("%s%s.offset(%s).write(%s.handle)\n", ind, p, j, v)
	case c.isBool:
		return fmt.Sprintf("%s%s.offset(%s).write(if %s { 1 } else { 0 })\n", ind, p, j, v)
	case c.isRune:
		return fmt.Sprintf("%s%s.offset(%s).cast<i32>().write(i32(%s))\n", ind, p, j, v)
	}
	return fmt.Sprintf("%s%s.offset(%s).cast<%s>().write(%s)\n", ind, p, j, c.slotTy, v)
}

func (g *gen) emitDovyBody(b *strings.Builder, f *fn, sym, owner string) {
	ind := ""
	if owner != "" {
		ind = "    "
	}
	b.WriteString("\n")
	doc := f.doc
	for _, p := range f.params {
		if p.ctx {
			doc = strings.TrimSpace(doc + "\n\nIts `context.Context` is `context.Background()`.")
		}
	}
	b.WriteString(g.docComment(doc, ind))
	var ps []string
	for _, p := range f.params {
		if p.ctx {
			continue
		}
		if p.c.inout {
			ps = append(ps, p.name+": inout "+p.c.dovy)
		} else {
			ps = append(ps, p.name+": "+p.c.dovy)
		}
	}
	ret := returnType(f)
	if f.field == "zero" {
		ret = owner
	}
	static := ""
	if f.static {
		static = "static "
	}
	fmt.Fprintf(b, "%spub %sfun %s(%s): %s = unsafe {\n", ind, static, f.dovy, strings.Join(ps, ", "), ret)
	in := ind + "    "
	fmt.Fprintf(b, "%slet goSlots = golang.slots(%d)\n", in, resultSlots(f))
	var args []string
	if f.recv != nil && !f.static {
		args = append(args, "handle")
	}
	var after strings.Builder
	for _, p := range f.params {
		if p.ctx {
			continue
		}
		pre, a, post := dovyIn(p, in)
		b.WriteString(pre)
		args = append(args, a...)
		after.WriteString(post)
	}
	// A channel result is a Dovy channel made before the call, whose end
	// the goroutine that moves its values calls.
	var chanIDs []string
	for i, r := range f.results {
		if r.k == kChan {
			v := fmt.Sprintf("v%d", i)
			fmt.Fprintf(b, "%slet %s = Channel<%s>()\n", in, v, r.elem.dovy)
			b.WriteString(dovyChanAdapter(r, v, v+"Id", in))
			args = append(args, v+"Id")
			chanIDs = append(chanIDs, v+"Id")
		}
	}
	args = append(args, "goSlots")
	fmt.Fprintf(b, "%slet goStatus = %s(%s)\n", in, sym, strings.Join(args, ", "))
	b.WriteString(after.String())
	if len(chanIDs) > 0 {
		fmt.Fprintf(b, "%sif goStatus != 0 {\n", in)
		for _, id := range chanIDs {
			fmt.Fprintf(b, "%s    golang.release(%s)\n", in, id)
		}
		fmt.Fprintf(b, "%s}\n", in)
	}
	fmt.Fprintf(b, "%sgolang.check(goStatus, goSlots)\n", in)
	if f.err {
		fmt.Fprintf(b, "%sif goStatus == 1 {\n%s    return Err(golang.takeError(goSlots))\n%s}\n", in, in, in)
	}
	if f.field == "zero" {
		fmt.Fprintf(b, "%slet v0 = %s(goSlots.read())\n", in, owner)
	} else {
		slot := 0
		for i, r := range f.results {
			if r.k != kChan {
				b.WriteString(dovyOut(r, fmt.Sprintf("v%d", i), slot, in))
			}
			slot += slots(r)
		}
	}
	fmt.Fprintf(b, "%sgolang.freeSlots(goSlots)\n", in)
	var vs []string
	n := len(f.results)
	if f.field == "zero" {
		n = 1
	}
	for i := 0; i < n; i++ {
		vs = append(vs, fmt.Sprintf("v%d", i))
	}
	val := "Unit"
	switch len(vs) {
	case 0:
	case 1:
		val = vs[0]
	default:
		val = "(" + strings.Join(vs, ", ") + ")"
	}
	if f.err {
		val = "Ok(" + val + ")"
	}
	fmt.Fprintf(b, "%s%s\n%s}\n", in, val, ind)
}

// ------------------------------------------------------------ constants

func (g *gen) constant(o *types.Const) (string, string) {
	doc := g.docComment(g.cur.docs[o.Name()], "")
	v := o.Val()
	b, _ := o.Type().Underlying().(*types.Basic)
	if b == nil {
		return "", "a constant of a type that does not cross"
	}
	typed := b.Info()&types.IsUntyped == 0
	switch v.Kind() {
	case constant.Bool:
		return fmt.Sprintf("%spub const %s: Bool = %v\n", doc, o.Name(), constant.BoolVal(v)), ""
	case constant.String:
		return fmt.Sprintf("%spub const %s: String = %s\n", doc, o.Name(), dovyString(constant.StringVal(v))), ""
	case constant.Int:
		if typed {
			c, why := g.conv(o.Type())
			if why != "" {
				return "", why
			}
			if c.isRune {
				r, _ := constant.Int64Val(v)
				return fmt.Sprintf("%spub const %s: Char = '\\u{%x}'\n", doc, o.Name(), dovyRune(rune(r))), ""
			}
			if c.k == kScalar && !c.isBool {
				if strings.HasPrefix(c.dovy, "f") {
					f, _ := constant.Float64Val(v)
					return fmt.Sprintf("%spub const %s: %s = %s\n", doc, o.Name(), c.dovy, floatLit(f)), ""
				}
				return fmt.Sprintf("%spub const %s: %s = %s\n", doc, o.Name(), c.dovy, intLit(v)), ""
			}
		}
		if i, ok := constant.Int64Val(v); ok {
			return fmt.Sprintf("%spub const %s: Int = %s\n", doc, o.Name(), intLit(constant.MakeInt64(i))), ""
		}
		if _, ok := constant.Uint64Val(v); ok {
			return fmt.Sprintf("%spub const %s: u64 = %s\n", doc, o.Name(), v.ExactString()), ""
		}
		return "", "an integer constant larger than 64 bits"
	case constant.Float:
		f, exact := constant.Float64Val(v)
		_ = exact
		t := "f64"
		if typed && b.Kind() == types.Float32 {
			t = "f32"
		}
		if typed {
			if c, _ := g.conv(o.Type()); c != nil && c.k == kScalar && !strings.HasPrefix(c.dovy, "f") {
				return "", "a constant of a type that does not cross"
			}
		}
		lit := floatLit(f)
		if lit == "" {
			return "", "a floating-point constant out of range"
		}
		return fmt.Sprintf("%spub const %s: %s = %s\n", doc, o.Name(), t, lit), ""
	}
	return "", "a complex constant"
}

func intLit(v constant.Value) string {
	s := v.ExactString()
	if s == "-9223372036854775808" {
		return "(-9223372036854775807 - 1)"
	}
	return s
}

func floatLit(f float64) string {
	if f != f || f > 1.7976931348623157e308 || f < -1.7976931348623157e308 {
		return ""
	}
	s := strconv.FormatFloat(f, 'g', -1, 64)
	if mant, exp, ok := strings.Cut(s, "e"); ok {
		if !strings.Contains(mant, ".") {
			mant += ".0"
		}
		exp = strings.TrimPrefix(exp, "+")
		return mant + "e" + exp
	}
	if !strings.Contains(s, ".") {
		s += ".0"
	}
	return s
}

func dovyRune(r rune) rune {
	if r < 0 || r > 0x10FFFF || (r >= 0xD800 && r <= 0xDFFF) {
		return 0xFFFD
	}
	return r
}

// A Dovy string literal of `s`.
func dovyString(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range strings.ToValidUTF8(s, "\uFFFD") {
		switch r {
		case '\n':
			b.WriteString(`\n`)
		case '\r':
			b.WriteString(`\r`)
		case '\t':
			b.WriteString(`\t`)
		case '\\':
			b.WriteString(`\\`)
		case '"':
			b.WriteString(`\"`)
		case '$':
			b.WriteString(`\$`)
		default:
			if r < 0x20 || r == 0x7F || (r >= 0x202A && r <= 0x202E) || (r >= 0x2066 && r <= 0x2069) || r == 0x200E || r == 0x200F || r == 0x061C {
				fmt.Fprintf(&b, `\u{%x}`, r)
			} else {
				b.WriteRune(r)
			}
		}
	}
	b.WriteByte('"')
	return b.String()
}

// ------------------------------------------------------------ the runtime

const runtimeGo = `// Generated by ` + generatorVersion + `: the conversions every binding uses. Do not edit.

package main

/*
#include <stdint.h>
#include <stdlib.h>
#include <stdbool.h>
#include <string.h>
*/
import "C"

import (
	"errors"
	"fmt"
	"reflect"
	"runtime"
	"runtime/cgo"
	"runtime/debug"
	"strings"
	"sync"
	"unicode/utf8"
	"unsafe"
)

// The archive is a library: Go needs a main package, which does nothing.
func main() {}

// ---- Dovy functions Go calls (a Go func parameter, the end of a channel)

// A Dovy function, by the number Dovy registered it under. When Go's
// collector frees it, the number is listed as dead, and Dovy forgets the
// function at its next registration.
type dovyFunc struct{ id int64 }

var (
	dovyDeadMu sync.Mutex
	dovyDeadIDs []int64
)

func dovyFuncOf(id int64) *dovyFunc {
	f := &dovyFunc{id}
	runtime.SetFinalizer(f, func(f *dovyFunc) { dovyDead(f.id) })
	return f
}

func dovyDead(id int64) {
	dovyDeadMu.Lock()
	dovyDeadIDs = append(dovyDeadIDs, id)
	dovyDeadMu.Unlock()
}

// Up to n dead numbers into ret; how many.
//
//export dovygo_dead
func dovygo_dead(ret *C.int64_t, n C.int64_t) C.int64_t {
	dovyDeadMu.Lock()
	defer dovyDeadMu.Unlock()
	k := min(int(n), len(dovyDeadIDs))
	copy(unsafe.Slice((*int64)(unsafe.Pointer(ret)), k), dovyDeadIDs[:k])
	dovyDeadIDs = dovyDeadIDs[k:]
	return C.int64_t(k)
}

//export dovygo_set_dispatch
func dovygo_set_dispatch(f unsafe.Pointer) { dovySetDispatch(f) }

// A second handle to the value behind h, which Go takes back.
//
//export dovygo_dup
func dovygo_dup(h C.int64_t) C.int64_t {
	if h == 0 {
		return 0
	}
	return C.int64_t(cgo.NewHandle(cgo.Handle(uintptr(h)).Value()))
}

// Call the function with the operation, its arguments in s and its results
// in r: 0 done, 1 an error (or a closed channel). A Dovy failure becomes
// a Go panic, which unwinds to the Go code that called Go, and so to the
// Dovy fiber that called it, if it was on this goroutine.
func (f *dovyFunc) call(op int64, s, r []int64) int32 {
	st := dovyInvoke(f.id, op, s, r)
	runtime.KeepAlive(f)
	switch st {
	case 2:
		panic("Dovy failure: " + dovyTakeString(r, 0))
	case 3:
		panic("a Dovy function called after it was released")
	}
	return st
}

// The error a Dovy function returned: the Go error it came from, or a
// new one with its text.
func dovyTakeError(r []int64) error {
	h := r[0]
	text := dovyTakeString(r, 1)
	if h != 0 {
		if e := dovyTake[error](h, true); e != nil {
			return e
		}
	}
	return errors.New(text)
}

// The string Dovy allocated at slot i, freed.
func dovyTakeString(s []int64, i int) string {
	v := dovyStringAt(s, i)
	C.free(unsafe.Pointer(uintptr(s[i])))
	s[i] = 0
	return v
}

func dovyTakeBytes(s []int64, i int) []byte {
	v := dovyBytes((*C.uint8_t)(unsafe.Pointer(uintptr(s[i]))), C.int64_t(s[i+1]))
	C.free(unsafe.Pointer(uintptr(s[i])))
	s[i] = 0
	if v == nil {
		v = []byte{}
	}
	return v
}

// The value behind a handle Dovy made for Go, which Go deletes.
func dovyTake[T any](h int64, nilOK bool) T {
	v := dovyGet[T](h, nilOK)
	if h != 0 {
		cgo.Handle(uintptr(h)).Delete()
	}
	return v
}

// What Go wrote into its copy of an ` + "`inout Bytes`" + `, back into Dovy's copy.
func dovyBytesBack(p *C.uint8_t, n C.int64_t, b []byte) {
	if p != nil && n > 0 {
		copy(unsafe.Slice((*byte)(unsafe.Pointer(p)), int(n)), b)
	}
}

// Values Go sends on ch go to the Dovy channel behind id, which is closed
// when ch is. Once Dovy closes its channel, what Go still sends is
// dropped, so Go's senders never block for good.
func dovyPumpIn[T any](ch <-chan T, id int64, n int, put func(s []int64, v T)) {
	f := dovyFuncOf(id)
	if ch == nil {
		// Nothing will ever come: the goroutine ends before it starts.
		f.call(2, make([]int64, 1), make([]int64, 5))
		return
	}
	go func() {
		open := true
		for v := range ch {
			if !open {
				continue
			}
			s := make([]int64, n)
			put(s, v)
			if f.call(0, s, make([]int64, 5)) != 0 {
				open = false
			}
		}
		f.call(2, make([]int64, 1), make([]int64, 5))
	}()
}

// A Go channel receiving what the Dovy channel behind id receives, closed
// when the Dovy channel is closed and drained.
func dovyPumpOut[T any](id int64, capacity int, get func(r []int64) T) chan T {
	ch := make(chan T, capacity)
	dovyPumpOutTo(ch, id, get)
	return ch
}

func dovyPumpOutTo[T any](ch chan<- T, id int64, get func(r []int64) T) {
	f := dovyFuncOf(id)
	if ch == nil {
		f.call(2, make([]int64, 1), make([]int64, 5))
		return
	}
	go func() {
		defer close(ch)
		for {
			r := make([]int64, 5)
			if f.call(0, make([]int64, 1), r) != 0 {
				// The Dovy channel is closed: the goroutine ends.
				f.call(2, make([]int64, 1), make([]int64, 5))
				return
			}
			ch <- get(r)
		}
	}()
}

func dovySlots(ret *C.int64_t, n int) []int64 {
	return unsafe.Slice((*int64)(unsafe.Pointer(ret)), n)
}

// A panic becomes status 2, with its text and Go's stack: the calling
// fiber fails with them (chapter 15.11). It never unwinds into Dovy.
func dovyRecover(st *C.int32_t, s []int64) {
	if r := recover(); r != nil {
		for i := range s {
			s[i] = 0
		}
		dovyPutString(s, 0, fmt.Sprint(r))
		dovyPutString(s, 2, string(debug.Stack()))
		*st = 2
	}
}

func dovyPutError(s []int64, err error) {
	dovyPutString(s, 0, err.Error())
	dovyPutString(s, 2, fmt.Sprintf("%T", err))
	s[4] = dovyNew(err)
}

func dovyString(p *C.char, n C.int64_t) string {
	if n <= 0 || p == nil {
		return ""
	}
	return string(unsafe.Slice((*byte)(unsafe.Pointer(p)), int(n)))
}

func dovyBytes(p *C.uint8_t, n C.int64_t) []byte {
	if p == nil {
		return nil
	}
	out := make([]byte, int(n))
	copy(out, unsafe.Slice((*byte)(unsafe.Pointer(p)), int(n)))
	return out
}

func dovyStringAt(s []int64, i int) string {
	return dovyString((*C.char)(unsafe.Pointer(uintptr(s[i]))), C.int64_t(s[i+1]))
}

func dovyScalars[T any](p *C.int64_t, n C.int64_t) []T {
	if p == nil {
		return nil
	}
	s := unsafe.Slice((*int64)(unsafe.Pointer(p)), int(n))
	out := make([]T, int(n))
	for i := range out {
		out[i] = *(*T)(unsafe.Pointer(&s[i]))
	}
	return out
}

func dovyBools[T ~bool](p *C.int64_t, n C.int64_t) []T {
	if p == nil {
		return nil
	}
	s := unsafe.Slice((*int64)(unsafe.Pointer(p)), int(n))
	out := make([]T, int(n))
	for i := range out {
		out[i] = s[i] != 0
	}
	return out
}

func dovyStrings[T ~string](p *C.int64_t, n C.int64_t) []T {
	if p == nil {
		return nil
	}
	s := unsafe.Slice((*int64)(unsafe.Pointer(p)), 2*int(n))
	out := make([]T, int(n))
	for i := range out {
		out[i] = T(dovyStringAt(s, 2*i))
	}
	return out
}

func dovyHandleList[T any](p *C.int64_t, n C.int64_t, get func(int64) T) []T {
	if p == nil {
		return nil
	}
	s := unsafe.Slice((*int64)(unsafe.Pointer(p)), int(n))
	out := make([]T, int(n))
	for i := range out {
		out[i] = get(s[i])
	}
	return out
}

func dovyMap[M ~map[K]V, K comparable, V any](kp, vp *C.int64_t, n C.int64_t, key func([]int64, int) K, value func([]int64, int) V) M {
	out := make(M, int(n))
	if kp == nil || vp == nil {
		return out
	}
	ks := unsafe.Slice((*int64)(unsafe.Pointer(kp)), 2*int(n))
	vs := unsafe.Slice((*int64)(unsafe.Pointer(vp)), 2*int(n))
	kw, vw := 1, 1
	var k0 K
	var v0 V
	if reflect.TypeOf(k0).Kind() == reflect.String {
		kw = 2
	}
	if reflect.TypeOf(&v0).Elem().Kind() == reflect.String {
		vw = 2
	}
	for i := 0; i < int(n); i++ {
		out[key(ks, kw*i)] = value(vs, vw*i)
	}
	return out
}

// The value behind a handle. A handle of 0 is nil, where nil is allowed.
func dovyGet[T any](h int64, nilOK bool) T {
	var zero T
	if h == 0 {
		if nilOK {
			return zero
		}
		panic(fmt.Sprintf("a null Go value where a %T is expected", zero))
	}
	v := cgo.Handle(uintptr(h)).Value()
	if v == nil {
		return zero
	}
	t, ok := v.(T)
	if !ok {
		panic(fmt.Sprintf("a Go %T where a %s is expected", v, reflect.TypeOf(&zero).Elem()))
	}
	return t
}

// A new handle to v, or 0 for nil.
func dovyNew(v any) int64 {
	if v == nil {
		return 0
	}
	switch r := reflect.ValueOf(v); r.Kind() {
	case reflect.Pointer, reflect.Map, reflect.Slice, reflect.Func, reflect.Chan, reflect.Interface, reflect.UnsafePointer:
		if r.IsNil() {
			return 0
		}
	}
	return int64(cgo.NewHandle(v))
}

// A handle to a copy of a value of a named type, held as a pointer.
func dovyNewCopy[T any](v T) int64 {
	return int64(cgo.NewHandle(&v))
}

func dovyMalloc(n int) unsafe.Pointer {
	p := C.malloc(C.size_t(n))
	if p == nil {
		panic("out of memory")
	}
	return p
}

func dovyRune(r rune) rune {
	if !utf8.ValidRune(r) {
		return utf8.RuneError
	}
	return r
}

// A copy of v in C memory, zero-terminated, at slot i, its length at i+1.
// Text that is not UTF-8 has its bad bytes replaced, as Dovy strings are.
func dovyPutString(s []int64, i int, v string) {
	v = strings.ToValidUTF8(v, "\uFFFD")
	p := dovyMalloc(len(v) + 1)
	b := unsafe.Slice((*byte)(p), len(v)+1)
	copy(b, v)
	b[len(v)] = 0
	s[i] = int64(uintptr(p))
	s[i+1] = int64(len(v))
}

func dovyPutBytes(s []int64, i int, v []byte) {
	p := dovyMalloc(len(v) + 1)
	copy(unsafe.Slice((*byte)(p), len(v)), v)
	s[i] = int64(uintptr(p))
	s[i+1] = int64(len(v))
}

func dovyPutScalars[T any](s []int64, i int, v []T) {
	p := dovyMalloc(8*len(v) + 8)
	a := unsafe.Slice((*int64)(p), len(v))
	for j, x := range v {
		a[j] = 0
		*(*T)(unsafe.Pointer(&a[j])) = x
	}
	s[i] = int64(uintptr(p))
	s[i+1] = int64(len(v))
}

func dovyPutBools[T ~bool](s []int64, i int, v []T) {
	p := dovyMalloc(8*len(v) + 8)
	a := unsafe.Slice((*int64)(p), len(v))
	for j, x := range v {
		a[j] = 0
		if x {
			a[j] = 1
		}
	}
	s[i] = int64(uintptr(p))
	s[i+1] = int64(len(v))
}

func dovyPutStrings[T ~string](s []int64, i int, v []T) {
	p := dovyMalloc(16*len(v) + 8)
	a := unsafe.Slice((*int64)(p), 2*len(v))
	for j, x := range v {
		dovyPutString(a, 2*j, string(x))
	}
	s[i] = int64(uintptr(p))
	s[i+1] = int64(len(v))
}

func dovyPutHandles[T any](s []int64, i int, v []T, put func(T) int64) {
	p := dovyMalloc(8*len(v) + 8)
	a := unsafe.Slice((*int64)(p), len(v))
	for j, x := range v {
		a[j] = put(x)
	}
	s[i] = int64(uintptr(p))
	s[i+1] = int64(len(v))
}

func dovyPutMap[M ~map[K]V, K comparable, V any](s []int64, i int, m M, key func([]int64, int, K), value func([]int64, int, V)) {
	kp := dovyMalloc(16*len(m) + 8)
	vp := dovyMalloc(16*len(m) + 8)
	ks := unsafe.Slice((*int64)(kp), 2*len(m)+1)
	vs := unsafe.Slice((*int64)(vp), 2*len(m)+1)
	kw, vw := 1, 1
	var k0 K
	var v0 V
	if reflect.TypeOf(k0).Kind() == reflect.String {
		kw = 2
	}
	if reflect.TypeOf(&v0).Elem().Kind() == reflect.String {
		vw = 2
	}
	j := 0
	for k, v := range m {
		key(ks, kw*j, k)
		value(vs, vw*j, v)
		j++
	}
	s[i] = int64(uintptr(kp))
	s[i+1] = int64(uintptr(vp))
	s[i+2] = int64(len(m))
}

//export dovygo_release
func dovygo_release(h C.int64_t) {
	defer func() { recover() }()
	if h != 0 {
		cgo.Handle(uintptr(h)).Delete()
	}
}

//export dovygo_show
func dovygo_show(h C.int64_t, ret *C.int64_t) (st C.int32_t) {
	s := dovySlots(ret, 5)
	defer dovyRecover(&st, s)
	v := cgo.Handle(uintptr(h)).Value()
	// A named value held as a pointer prints as the value, unless the
	// pointer prints itself.
	_, stringer := v.(fmt.Stringer)
	_, isErr := v.(error)
	if r := reflect.ValueOf(v); !stringer && !isErr && r.Kind() == reflect.Pointer && !r.IsNil() && r.Elem().Kind() == reflect.Struct {
		v = r.Elem().Interface()
	}
	dovyPutString(s, 0, fmt.Sprint(v))
	return 0
}

//export dovygo_type
func dovygo_type(h C.int64_t, ret *C.int64_t) (st C.int32_t) {
	s := dovySlots(ret, 5)
	defer dovyRecover(&st, s)
	dovyPutString(s, 0, fmt.Sprintf("%T", cgo.Handle(uintptr(h)).Value()))
	return 0
}

//export dovygo_same
func dovygo_same(a, b C.int64_t) C.int32_t {
	defer func() { recover() }()
	x := cgo.Handle(uintptr(a)).Value()
	y := cgo.Handle(uintptr(b)).Value()
	if reflect.TypeOf(x) == reflect.TypeOf(y) && reflect.TypeOf(x).Comparable() && x == y {
		return 1
	}
	return 0
}

//export dovygo_box_string
func dovygo_box_string(p *C.char, n C.int64_t) C.int64_t {
	return C.int64_t(cgo.NewHandle(dovyString(p, n)))
}

//export dovygo_box_int
func dovygo_box_int(v C.int64_t) C.int64_t { return C.int64_t(cgo.NewHandle(int(v))) }

//export dovygo_box_float
func dovygo_box_float(v C.double) C.int64_t { return C.int64_t(cgo.NewHandle(float64(v))) }

//export dovygo_box_bool
func dovygo_box_bool(v C.bool) C.int64_t { return C.int64_t(cgo.NewHandle(bool(v))) }

//export dovygo_box_bytes
func dovygo_box_bytes(p *C.uint8_t, n C.int64_t) C.int64_t {
	return C.int64_t(cgo.NewHandle(dovyBytes(p, n)))
}

// The value behind a handle as Dovy reads it back: 0 not that kind, 1 it
// is, with the value in the slots.
//
//export dovygo_unbox
func dovygo_unbox(h C.int64_t, want C.int32_t, ret *C.int64_t) (st C.int32_t) {
	s := dovySlots(ret, 5)
	defer dovyRecover(&st, s)
	r := reflect.ValueOf(cgo.Handle(uintptr(h)).Value())
	switch want {
	case 0:
		if r.Kind() == reflect.String {
			dovyPutString(s, 0, r.String())
			return 1
		}
	case 1:
		if r.CanInt() {
			s[0] = r.Int()
			return 1
		}
		if r.CanUint() && r.Uint() <= 1<<63-1 {
			s[0] = int64(r.Uint())
			return 1
		}
	case 2:
		if r.CanFloat() {
			*(*float64)(unsafe.Pointer(&s[0])) = r.Float()
			return 1
		}
	case 3:
		if r.Kind() == reflect.Bool {
			if r.Bool() {
				s[0] = 1
			}
			return 1
		}
	case 4:
		if r.Kind() == reflect.Slice && r.Type().Elem().Kind() == reflect.Uint8 {
			dovyPutBytes(s, 0, r.Bytes())
			return 1
		}
	}
	return 0
}
`

// The C side of calling Dovy: the address of Dovy's dispatch function,
// set once by the Dovy program, and the call through it. A file of its
// own, since cgo allows C definitions only in files without //export.
const callbackGo = `// Generated by ` + generatorVersion + `: the call from Go into Dovy. Do not edit.

package main

/*
#include <stdint.h>
typedef int32_t (*dovy_dispatch_t)(int64_t, int64_t, int64_t*, int64_t*);
static dovy_dispatch_t dovy_dispatch_fn;
static void dovy_set_dispatch_fn(void* f) { dovy_dispatch_fn = (dovy_dispatch_t)f; }
static int32_t dovy_invoke(int64_t id, int64_t op, int64_t* a, int64_t* r) {
	if (!dovy_dispatch_fn) return 3;
	return dovy_dispatch_fn(id, op, a, r);
}
*/
import "C"

import "unsafe"

func dovySetDispatch(f unsafe.Pointer) { C.dovy_set_dispatch_fn(f) }

func dovyInvoke(id, op int64, s, r []int64) int32 {
	return int32(C.dovy_invoke(C.int64_t(id), C.int64_t(op), (*C.int64_t)(unsafe.Pointer(&s[0])), (*C.int64_t)(unsafe.Pointer(&r[0]))))
}
`

// ------------------------------------------------------------ Go calling Dovy

// `dovy-gobridge -header H -lib NAME -module PATH -out DIR`: the Go
// package of a Dovy C library (`[lib] type = "c"` with `go = "PATH"`,
// chapter 15.11), from the header `dovy build` wrote. DIR gets `go.mod`,
// `NAME.go` with one Go function per exported function, and the archive
// and header are copied beside them by the caller: the package is whole,
// so a Go module requires it with a `replace` to the directory.
func goPackage(args []string) {
	opts := map[string]string{}
	for i := 0; i+1 < len(args); i += 2 {
		opts[strings.TrimPrefix(args[i], "-")] = args[i+1]
	}
	header, lib, module, out := opts["header"], opts["lib"], opts["module"], opts["out"]
	if header == "" || lib == "" || module == "" || out == "" {
		fatal("usage: dovy-gobridge -header H -lib NAME -module PATH -out DIR")
	}
	text, err := os.ReadFile(header)
	if err != nil {
		fatal(err.Error())
	}
	pkg := goPackageName(module)
	proto := regexp.MustCompile(`^(.+?)\s*\b([A-Za-z_][A-Za-z0-9_]*)\((.*)\);$`)
	var funcs strings.Builder
	var skipped []string
	used := map[string]bool{}
	sc := bufio.NewScanner(bytes.NewReader(text))
	for sc.Scan() {
		line := strings.TrimSpace(sc.Text())
		m := proto.FindStringSubmatch(line)
		if m == nil || strings.HasPrefix(line, "typedef") {
			continue
		}
		ret, name, params := strings.TrimSpace(m[1]), m[2], strings.TrimSpace(m[3])
		f, why := goWrapper(lib, ret, name, params, used)
		if why != "" {
			skipped = append(skipped, fmt.Sprintf("// - %s: %s", name, why))
			continue
		}
		funcs.WriteString(f)
	}
	var b strings.Builder
	fmt.Fprintf(&b, "// Generated by %s from %s.h: the Dovy library `%s` for Go\n// (chapter 15.11). Do not edit: `dovy build` writes it again.\n\n", generatorVersion, lib, lib)
	fmt.Fprintf(&b, "// Package %s calls the Dovy library `%s`, linked from lib%s.a. Its\n", pkg, lib, lib)
	b.WriteString("// functions may be called from any goroutine: Dovy's runtime starts at\n// the first call, on threads of its own.\n")
	fmt.Fprintf(&b, "package %s\n\n", pkg)
	b.WriteString("/*\n#cgo CFLAGS: -I${SRCDIR}/include\n")
	fmt.Fprintf(&b, "#cgo LDFLAGS: ${SRCDIR}/lib%s.a\n", lib)
	b.WriteString("#cgo linux LDFLAGS: -lpthread -ldl -lm\n#cgo freebsd LDFLAGS: -lpthread -lm\n#cgo darwin LDFLAGS: -framework CoreFoundation -framework Security\n")
	fmt.Fprintf(&b, "#include <stdlib.h>\n#include \"%s.h\"\n*/\nimport \"C\"\n\nimport \"unsafe\"\n\nvar _ unsafe.Pointer\n", lib)
	b.WriteString(funcs.String())
	if len(skipped) > 0 {
		b.WriteString("\n// Not wrapped (call them through cgo with the header):\n")
		for _, l := range skipped {
			b.WriteString(l + "\n")
		}
	}
	if err := os.MkdirAll(out, 0o755); err != nil {
		fatal(err.Error())
	}
	if err := writeIfChanged(filepath.Join(out, lib+".go"), b.String()); err != nil {
		fatal(err.Error())
	}
	if err := writeIfChanged(filepath.Join(out, "go.mod"), fmt.Sprintf("module %s\n\ngo 1.21\n", module)); err != nil {
		fatal(err.Error())
	}
}

// The name Go gives the package of an import path, by convention.
func goPackageName(module string) string {
	parts := strings.Split(strings.Trim(module, "/"), "/")
	last := parts[len(parts)-1]
	if len(parts) > 1 && regexp.MustCompile(`^v[0-9]+$`).MatchString(last) {
		last = parts[len(parts)-2]
	}
	last = strings.SplitN(last, ".", 2)[0]
	last = strings.TrimSuffix(strings.TrimPrefix(last, "go-"), "-go")
	return strings.Map(func(r rune) rune {
		if r == '-' {
			return '_'
		}
		return r
	}, last)
}

var cToGo = map[string][2]string{
	"int8_t": {"int8", "C.int8_t"}, "int16_t": {"int16", "C.int16_t"}, "int32_t": {"int32", "C.int32_t"}, "int64_t": {"int64", "C.int64_t"},
	"uint8_t": {"uint8", "C.uint8_t"}, "uint16_t": {"uint16", "C.uint16_t"}, "uint32_t": {"uint32", "C.uint32_t"}, "uint64_t": {"uint64", "C.uint64_t"},
	"double": {"float64", "C.double"}, "float": {"float32", "C.float"}, "bool": {"bool", "C.bool"},
	"intptr_t": {"int", "C.intptr_t"}, "uintptr_t": {"uintptr", "C.uintptr_t"}, "size_t": {"uint", "C.size_t"},
}

// The Go function wrapping the C function `name`, or why there is none.
func goWrapper(lib, ret, name, params string, used map[string]bool) (string, string) {
	goName := exportedName(strings.TrimPrefix(name, lib+"_"))
	for used[goName] {
		goName += "_"
	}
	used[goName] = true
	var ps, args, pre []string
	if params != "void" && params != "" {
		for i, p := range strings.Split(params, ",") {
			p = strings.TrimSpace(p)
			at := strings.LastIndexAny(p, " *")
			ty, pn := strings.TrimSpace(p[:at+1]), p[at+1:]
			if pn == "" || goKeyword[pn] {
				pn = fmt.Sprintf("a%d%s", i, pn)
			}
			switch {
			case ty == "const char *" || ty == "char *":
				ps = append(ps, pn+" string")
				pre = append(pre, fmt.Sprintf("\tc%s := C.CString(%s)\n\tdefer C.free(unsafe.Pointer(c%s))\n", pn, pn, pn))
				args = append(args, "c"+pn)
			case strings.HasSuffix(ty, "*"):
				ps = append(ps, pn+" unsafe.Pointer")
				args = append(args, "("+cPointer(ty)+")("+pn+")")
			default:
				t, ok := cToGo[ty]
				if !ok {
					return "", "its parameter `" + p + "` is a C type of its own"
				}
				ps = append(ps, pn+" "+t[0])
				args = append(args, t[1]+"("+pn+")")
			}
		}
	}
	call := "C." + name + "(" + strings.Join(args, ", ") + ")"
	var body, result string
	switch {
	case ret == "void":
		body = "\t" + call + "\n"
	case ret == "const char *" || ret == "char *":
		result = " string"
		body = "\treturn C.GoString(" + call + ")\n"
	case strings.HasSuffix(ret, "*"):
		result = " unsafe.Pointer"
		body = "\treturn unsafe.Pointer(" + call + ")\n"
	default:
		t, ok := cToGo[ret]
		if !ok {
			return "", "its result is a C type of its own"
		}
		result = " " + t[0]
		body = "\treturn " + t[0] + "(" + call + ")\n"
	}
	return fmt.Sprintf("\n// %s calls the Dovy function exported as `%s`.\nfunc %s(%s)%s {\n%s%s}\n", goName, name, goName, strings.Join(ps, ", "), result, strings.Join(pre, ""), body), ""
}

// A C pointer type as cgo names it: `*C.int64_t` for `int64_t *`.
func cPointer(ty string) string {
	base := strings.TrimSpace(strings.TrimSuffix(strings.TrimPrefix(ty, "const "), "*"))
	if base == "void" {
		return "unsafe.Pointer"
	}
	if strings.HasPrefix(base, "struct ") {
		return "*C.struct_" + strings.TrimPrefix(base, "struct ")
	}
	return "*C." + base
}

// `snake_case` as an exported Go name: `MlLength`.
func exportedName(s string) string {
	var b strings.Builder
	for _, part := range strings.Split(s, "_") {
		if part == "" {
			continue
		}
		b.WriteString(strings.ToUpper(part[:1]) + part[1:])
	}
	if b.Len() == 0 {
		return "X" + s
	}
	return b.String()
}

var goKeyword = map[string]bool{"break": true, "case": true, "chan": true, "const": true, "continue": true, "default": true, "defer": true, "else": true, "fallthrough": true, "for": true, "func": true, "go": true, "goto": true, "if": true, "import": true, "interface": true, "map": true, "package": true, "range": true, "return": true, "select": true, "struct": true, "switch": true, "type": true, "var": true}
