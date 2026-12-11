// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in Go, written as main.dovy is: interfaces and structs for
// the tree's nodes, a slice of slots for the variables.

package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

type Expr interface{ Eval(env []int64) int64 }
type Stmt interface{ Run(env []int64) }

type Num struct{ value int64 }
type Var struct{ slot int }
type Bin struct {
	op          byte
	left, right Expr
}
type Assign struct {
	slot  int
	value Expr
}
type If struct {
	test           Expr
	yes, otherwise []Stmt
}
type While struct {
	test Expr
	body []Stmt
}

func (n *Num) Eval(env []int64) int64 { return n.value }
func (v *Var) Eval(env []int64) int64 { return env[v.slot] }
func (b *Bin) Eval(env []int64) int64 {
	l, r := b.left.Eval(env), b.right.Eval(env)
	switch b.op {
	case '+':
		return l + r
	case '*':
		return l * r
	case '/':
		return l / r
	case '%':
		return l % r
	case '<':
		if l < r {
			return 1
		}
		return 0
	default:
		if l == r {
			return 1
		}
		return 0
	}
}
func (a *Assign) Run(env []int64) { env[a.slot] = a.value.Eval(env) }
func (s *If) Run(env []int64) {
	if s.test.Eval(env) != 0 {
		for _, t := range s.yes {
			t.Run(env)
		}
	} else {
		for _, t := range s.otherwise {
			t.Run(env)
		}
	}
}
func (s *While) Run(env []int64) {
	for s.test.Eval(env) != 0 {
		for _, t := range s.body {
			t.Run(env)
		}
	}
}

// A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
type Token struct {
	kind  int
	text  string
	value int64
}

func digit(c byte) bool  { return c >= '0' && c <= '9' }
func letter(c byte) bool { return c >= 'a' && c <= 'z' }

func tokens(source string) []Token {
	var out []Token
	i, n := 0, len(source)
	for i < n {
		c := source[i]
		if c == ' ' || c == '\n' {
			i++
		} else if digit(c) {
			var value int64
			for i < n && digit(source[i]) {
				value = value*10 + int64(source[i]-'0')
				i++
			}
			out = append(out, Token{0, "", value})
		} else if letter(c) {
			start := i
			for i < n && (letter(source[i]) || digit(source[i])) {
				i++
			}
			out = append(out, Token{1, source[start:i], 0})
		} else if c == '=' && i+1 < n && source[i+1] == '=' {
			out = append(out, Token{2, "==", 0})
			i += 2
		} else {
			out = append(out, Token{2, source[i : i+1], 0})
			i++
		}
	}
	return append(out, Token{3, "", 0})
}

type Parser struct {
	tokens []Token
	at     int
	names  map[string]int
}

func (p *Parser) slot(name string) int {
	if known, ok := p.names[name]; ok {
		return known
	}
	made := len(p.names)
	p.names[name] = made
	return made
}

func (p *Parser) symbol(text string) bool {
	return p.tokens[p.at].kind == 2 && p.tokens[p.at].text == text
}

func (p *Parser) skip(text string) {
	if !p.symbol(text) {
		panic("expected " + text)
	}
	p.at++
}

func (p *Parser) primary() Expr {
	t := p.tokens[p.at]
	p.at++
	if t.kind == 0 {
		return &Num{t.value}
	}
	if t.kind == 1 {
		return &Var{p.slot(t.text)}
	}
	inner := p.comparison()
	p.skip(")")
	return inner
}

func (p *Parser) product() Expr {
	left := p.primary()
	for p.symbol("*") || p.symbol("/") || p.symbol("%") {
		op := p.tokens[p.at].text[0]
		p.at++
		left = &Bin{op, left, p.primary()}
	}
	return left
}

func (p *Parser) sum() Expr {
	left := p.product()
	for p.symbol("+") {
		p.at++
		left = &Bin{'+', left, p.product()}
	}
	return left
}

func (p *Parser) comparison() Expr {
	left := p.sum()
	if p.symbol("<") {
		p.at++
		return &Bin{'<', left, p.sum()}
	}
	if p.symbol("==") {
		p.at++
		return &Bin{'=', left, p.sum()}
	}
	return left
}

func (p *Parser) block() []Stmt {
	p.skip("{")
	var out []Stmt
	for !p.symbol("}") {
		out = append(out, p.statement())
	}
	p.skip("}")
	return out
}

func (p *Parser) statement() Stmt {
	t := p.tokens[p.at]
	p.at++
	if t.text == "while" {
		test := p.comparison()
		return &While{test, p.block()}
	}
	if t.text == "if" {
		test := p.comparison()
		yes := p.block()
		var otherwise []Stmt
		if p.tokens[p.at].kind == 1 && p.tokens[p.at].text == "else" {
			p.at++
			otherwise = p.block()
		}
		return &If{test, yes, otherwise}
	}
	target := p.slot(t.text)
	p.skip("=")
	value := p.comparison()
	p.skip(";")
	return &Assign{target, value}
}

func (p *Parser) program() []Stmt {
	var out []Stmt
	for p.tokens[p.at].kind != 3 {
		out = append(out, p.statement())
	}
	return out
}

func source(size int64) string {
	var text strings.Builder
	for v := 0; v < 16; v++ {
		fmt.Fprintf(&text, "v%d = %d;\n", v, v+1)
	}
	fmt.Fprintf(&text, "n = 0;\nwhile n < %d {\n", size)
	var x int64 = 1
	for i := 0; i < 120; i++ {
		x = x * 48271 % 2147483647
		a, b, c, k := x%16, x/16%16, x/256%16, x/4096%97+2
		switch x / 1048576 % 4 {
		case 0:
			fmt.Fprintf(&text, "v%d = (v%d * %d + v%d) %% 9973;\n", a, b, k, c)
		case 1:
			test := "=="
			if k%2 == 0 {
				test = "<"
			}
			fmt.Fprintf(&text, "if v%d %s v%d { v%d = (v%d + %d) %% 9973; } else { v%d = (v%d * 3 + v%d) %% 9973; }\n", b, test, c, a, a, k, a, a, b)
		case 2:
			fmt.Fprintf(&text, "v%d = (v%d + v%d * v%d + %d) %% 9973;\n", a, b, c, c, k)
		default:
			fmt.Fprintf(&text, "t = 0; while t < %d { t = t + 1; v%d = (v%d + v%d / (t + 1) + t) %% 9973; }\n", k%5+1, a, a, b)
		}
	}
	text.WriteString("n = n + 1;\n}\n")
	return text.String()
}

func main() {
	var size int64 = 1000
	if len(os.Args) > 1 {
		size, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	all := tokens(source(size))
	parser := &Parser{tokens: all, names: map[string]int{}}
	program := parser.program()
	env := make([]int64, len(parser.names))
	for _, s := range program {
		s.Run(env)
	}
	var sum int64
	for v := 0; v < 16; v++ {
		sum = (sum*31 + env[parser.names["v"+strconv.Itoa(v)]]) % 1000000007
	}
	fmt.Println(len(all), sum)
}
