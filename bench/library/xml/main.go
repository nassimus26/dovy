// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The same as main.dovy with encoding/xml.
package main

import (
	"encoding/xml"
	"fmt"
	"io"
	"math"
	"os"
	"strings"
	"time"
)

type Element struct {
	name       string
	attributes []xml.Attr
	children   []*Element
	text       string
}

type Line struct {
	Sku   string  `xml:"sku"`
	Count int     `xml:"count"`
	Price float64 `xml:"price"`
}
type Customer struct {
	Name string `xml:"name"`
	City string `xml:"city"`
	Vip  bool   `xml:"vip,attr"`
}
type Order struct {
	Id       int      `xml:"id,attr"`
	Customer Customer `xml:"customer"`
	Note     string   `xml:"note"`
	Lines    []Line   `xml:"lines>item"`
}
type Orders struct {
	Day    string  `xml:"day,attr"`
	Orders []Order `xml:"orders>item"`
}

func text(orders int) string {
	x := 42
	next := func(n int) int {
		x = (x*1103515245 + 12345) % 2147483648
		return x / 65536 % n
	}
	names := []string{"Alice Martin", "Bruno Costa", "Chloé Dupont", "David Stone"}
	cities := []string{"Paris", "Lyon", "Berlin", "Oslo"}
	var out strings.Builder
	out.WriteString("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- The orders of the day -->\n<Orders day=\"today\">\n  <orders>\n")
	for i := 1; i <= orders; i++ {
		fmt.Fprintf(&out, "    <item id=\"%d\">\n", i*1000+next(1000))
		fmt.Fprintf(&out, "      <customer vip=\"%t\">\n", next(2) == 1)
		fmt.Fprintf(&out, "        <name>%s</name>\n", names[next(4)])
		fmt.Fprintf(&out, "        <city>%s</city>\n      </customer>\n", cities[next(4)])
		if next(4) == 0 {
			fmt.Fprintf(&out, "      <note><![CDATA[Leave at door %d: ring & wait]]></note>\n", next(100))
		} else {
			fmt.Fprintf(&out, "      <note>Leave at door %d: ring &amp; wait &lt;twice&gt;</note>\n", next(100))
		}
		out.WriteString("      <lines>\n")
		for k := next(3); k >= 0; k-- {
			sku, count, whole, part := next(9000)+1000, next(20)+1, next(300), next(9)+1
			fmt.Fprintf(&out, "        <item><sku>A%d</sku><count>%d</count><price>%d.%d</price></item>\n", sku, count, whole, part)
		}
		out.WriteString("      </lines>\n    </item>\n")
	}
	out.WriteString("  </orders>\n</Orders>\n")
	return out.String()
}

func parse(s string) *Element {
	d := xml.NewDecoder(strings.NewReader(s))
	var open []*Element
	root := &Element{}
	open = append(open, root)
	for {
		t, err := d.Token()
		if err == io.EOF {
			return root.children[0]
		}
		must(err)
		top := open[len(open)-1]
		switch t := t.(type) {
		case xml.StartElement:
			e := &Element{name: t.Name.Local, attributes: t.Attr}
			top.children = append(top.children, e)
			open = append(open, e)
		case xml.EndElement:
			open = open[:len(open)-1]
		case xml.CharData:
			top.text += string(t)
		}
	}
}

func check(e *Element) int {
	n := 1 + len(e.name)
	if len(e.children) == 0 {
		n += len(e.text)
	}
	for _, a := range e.attributes {
		n += len(a.Name.Local) + len(a.Value)
	}
	for _, c := range e.children {
		n += check(c)
	}
	return n
}

func checkOrders(o Orders) int {
	n := len(o.Day)
	for _, a := range o.Orders {
		n += a.Id + len(a.Note) + len(a.Customer.Name) + len(a.Customer.City)
		for _, l := range a.Lines {
			n += l.Count + len(l.Sku) + int(math.Round(l.Price*10))
		}
	}
	return n
}

func measure[T any](name string, size, turns int, check func(T) int, work func() T) {
	last := work()
	start := time.Now()
	for i := 0; i < turns; i++ {
		last = work()
	}
	ns := float64(time.Since(start).Nanoseconds()) / float64(turns)
	fmt.Println(name, size, ns, check(last))
}

func must(err error) {
	if err != nil {
		panic(err)
	}
}

func main() {
	for _, orders := range []int{10, 2000} {
		source := text(orders)
		turns := max(3, 5000/orders)
		fmt.Fprintln(os.Stderr, "size", orders, len(source))
		decode := func(b []byte) (o Orders) { must(xml.Unmarshal(b, &o)); return }
		bytes := []byte(source)
		measure("parse", orders, turns, check, func() *Element { return parse(source) })
		measure("decode", orders, turns, checkOrders, func() Orders { return decode(bytes) })
		all := decode(bytes)
		measure("encode", orders, turns, func(b []byte) int { return checkOrders(decode(b)) }, func() []byte { b, err := xml.Marshal(all); must(err); return b })
	}
}
