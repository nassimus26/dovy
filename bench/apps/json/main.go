// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in Go, written as main.dovy is: a tree of values written out as
// JSON text by hand, parsed back by a recursive-descent parser, summed,
// and written again.

package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

const (
	Null = iota
	Bool
	Int
	Str
	Arr
	Obj
)

type Field struct {
	key   string
	value *Value
}

type Value struct {
	tag    int
	n      int64
	s      string
	items  []*Value
	fields []Field
}

func record(i, x int64) *Value {
	tags := []*Value{{tag: Str, s: "t" + strconv.FormatInt(x%7, 10)}, {tag: Str, s: "t" + strconv.FormatInt(x/7%11, 10)}}
	if x%3 == 0 {
		tags = append(tags, &Value{tag: Str, s: "t" + strconv.FormatInt(x/77%13, 10)})
	}
	var active int64
	if x%2 == 0 {
		active = 1
	}
	fields := []Field{
		{"id", &Value{tag: Int, n: i}},
		{"name", &Value{tag: Str, s: "user-" + strconv.FormatInt(x%10000, 10)}},
		{"active", &Value{tag: Bool, n: active}},
		{"score", &Value{tag: Int, n: x%1000 - 500}},
		{"tags", &Value{tag: Arr, items: tags}},
		{"pos", &Value{tag: Obj, fields: []Field{{"x", &Value{tag: Int, n: x % 640}}, {"y", &Value{tag: Int, n: x / 640 % 480}}}}},
	}
	if x%5 == 0 {
		fields = append(fields, Field{"note", &Value{tag: Str, s: "said \"hi\"\\\n\tbye"}})
	}
	if x%11 == 0 {
		fields = append(fields, Field{"parent", &Value{tag: Null}})
	}
	return &Value{tag: Obj, fields: fields}
}

func writeStr(s string, out *strings.Builder) {
	out.WriteByte('"')
	for i := 0; i < len(s); i++ {
		switch c := s[i]; c {
		case '"':
			out.WriteString("\\\"")
		case '\\':
			out.WriteString("\\\\")
		case '\n':
			out.WriteString("\\n")
		case '\t':
			out.WriteString("\\t")
		default:
			out.WriteByte(c)
		}
	}
	out.WriteByte('"')
}

func write(v *Value, out *strings.Builder) {
	switch v.tag {
	case Null:
		out.WriteString("null")
	case Bool:
		if v.n != 0 {
			out.WriteString("true")
		} else {
			out.WriteString("false")
		}
	case Int:
		out.WriteString(strconv.FormatInt(v.n, 10))
	case Str:
		writeStr(v.s, out)
	case Arr:
		out.WriteByte('[')
		for i, item := range v.items {
			if i > 0 {
				out.WriteByte(',')
			}
			write(item, out)
		}
		out.WriteByte(']')
	default:
		out.WriteByte('{')
		for i, f := range v.fields {
			if i > 0 {
				out.WriteByte(',')
			}
			writeStr(f.key, out)
			out.WriteByte(':')
			write(f.value, out)
		}
		out.WriteByte('}')
	}
}

type Parser struct {
	s string
	i int
}

func (p *Parser) skip() {
	for p.i < len(p.s) && (p.s[p.i] == ' ' || p.s[p.i] == '\n' || p.s[p.i] == '\t' || p.s[p.i] == '\r') {
		p.i++
	}
}

func (p *Parser) str() string {
	p.i++ // the opening quote
	var out strings.Builder
	start := p.i
	for {
		switch p.s[p.i] {
		case '"':
			out.WriteString(p.s[start:p.i])
			p.i++
			return out.String()
		case '\\':
			out.WriteString(p.s[start:p.i])
			e := p.s[p.i+1]
			switch e {
			case 'n':
				e = '\n'
			case 't':
				e = '\t'
			}
			out.WriteByte(e)
			p.i += 2
			start = p.i
		default:
			p.i++
		}
	}
}

func (p *Parser) value() *Value {
	p.skip()
	switch c := p.s[p.i]; c {
	case '{':
		p.i++
		v := &Value{tag: Obj}
		p.skip()
		if p.s[p.i] == '}' {
			p.i++
			return v
		}
		for {
			p.skip()
			key := p.str()
			p.skip()
			p.i++ // the colon
			v.fields = append(v.fields, Field{key, p.value()})
			p.skip()
			c := p.s[p.i]
			p.i++
			if c == '}' {
				return v
			}
		}
	case '[':
		p.i++
		v := &Value{tag: Arr}
		p.skip()
		if p.s[p.i] == ']' {
			p.i++
			return v
		}
		for {
			v.items = append(v.items, p.value())
			p.skip()
			c := p.s[p.i]
			p.i++
			if c == ']' {
				return v
			}
		}
	case '"':
		return &Value{tag: Str, s: p.str()}
	case 't':
		p.i += 4
		return &Value{tag: Bool, n: 1}
	case 'f':
		p.i += 5
		return &Value{tag: Bool}
	case 'n':
		p.i += 4
		return &Value{tag: Null}
	default:
		negative := c == '-'
		if negative {
			p.i++
		}
		var n int64
		for p.i < len(p.s) && p.s[p.i] >= '0' && p.s[p.i] <= '9' {
			n = n*10 + int64(p.s[p.i]-'0')
			p.i++
		}
		if negative {
			n = -n
		}
		return &Value{tag: Int, n: n}
	}
}

func field(obj *Value, key string) *Value {
	for _, f := range obj.fields {
		if f.key == key {
			return f.value
		}
	}
	return nil
}

func main() {
	var size int64 = 1000
	if len(os.Args) > 1 {
		size, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	var x int64 = 1
	records := make([]*Value, 0)
	for i := int64(0); i < size; i++ {
		x = x * 48271 % 2147483647
		records = append(records, record(i, x))
	}
	var text strings.Builder
	write(&Value{tag: Arr, items: records}, &text)
	p := &Parser{s: text.String()}
	doc := p.value()
	var active, score, tags, names, notes int64
	for _, r := range doc.items {
		if field(r, "active").n != 0 {
			active++
			score += field(r, "score").n
		}
		tags += int64(len(field(r, "tags").items))
		names += int64(len(field(r, "name").s))
		pos := field(r, "pos")
		score += field(pos, "x").n * field(pos, "y").n % 7
		if note := field(r, "note"); note != nil {
			notes += int64(len(note.s))
		}
	}
	var again strings.Builder
	write(doc, &again)
	fmt.Println(text.Len(), again.Len(), len(doc.items), active, score, tags, names, notes)
}
