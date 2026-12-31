// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in Go: the nine steps of main.dovy, with interfaces for the rules
// and the JSON values, closures, generic functions, errors as values, and
// one goroutine per parcel.

package main

import (
	"cmp"
	"errors"
	"fmt"
	"math"
	"math/bits"
	"os"
	"slices"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

const (
	zones    = 64
	tariffs  = 8
	tourSize = 100
	threads  = 4
	depots   = 16
	listed   = 1000
	mod      = 1000000007
	report   = "parcels.json"
)

var words = [32]string{
	"amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
	"inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
	"quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
	"yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
}

type Service int

const (
	Standard Service = iota
	Express
	Night
	Bulk
)

var services = [4]string{"standard", "express", "night", "bulk"}

// Dice gives numbers from a Lehmer generator, the same in every language.
type Dice struct{ state int }

func (d *Dice) next(n int) int {
	d.state = int(uint64(d.state) * 48271 % 2147483647)
	return int(uint64(d.state) % uint64(n))
}

func mix(check, n int) int { return int(uint64(check*31+n) % mod) }

// ---------------------------------------------------------------- write

func writeOrders(size int) string {
	customers := size/256 + 1
	var sb strings.Builder
	sb.Grow(size*72 + 64)
	line := make([]byte, 0, 128)
	dice := Dice{1}
	for id := 0; id < size; id++ {
		family := words[dice.next(32)]
		number := dice.next(customers)
		zone := dice.next(zones)
		grams := 100 + dice.next(29900)
		service := services[dice.next(4)]
		x := dice.next(10000)
		y := dice.next(10000)
		first := words[dice.next(32)]
		second := words[dice.next(32)]
		box := dice.next(1000)
		quoted := dice.next(8) == 0
		damage := dice.next(40)
		if damage == 3 {
			zone += zones
		}
		if damage == 2 {
			service = "rocket"
		}
		point := byte('.')
		if damage == 1 {
			point = 'x'
		}
		line = strconv.AppendInt(line[:0], int64(id), 10)
		line = append(append(append(line, ';'), family...), '-')
		line = append(strconv.AppendInt(line, int64(number), 10), ';')
		line = append(strconv.AppendInt(line, int64(zone), 10), ';')
		line = strconv.AppendInt(line, int64(grams/1000), 10)
		line = append(line, point, byte('0'+grams/100%10), byte('0'+grams/10%10), byte('0'+grams%10), ';')
		line = append(line, service...)
		if damage != 0 {
			line = append(strconv.AppendInt(append(line, ';'), int64(x), 10), ';')
			line = append(strconv.AppendInt(line, int64(y), 10), ';')
			if quoted {
				line = append(append(append(line, '"'), first...), ` ""`...)
				line = append(append(line, second...), `""; box`...)
				line = append(strconv.AppendInt(line, int64(box), 10), '"')
			} else {
				line = append(append(append(append(line, first...), ' '), second...), " box"...)
				line = strconv.AppendInt(line, int64(box), 10)
			}
		}
		sb.Write(append(line, '\n'))
	}
	return sb.String()
}

// ---------------------------------------------------------------- parse

type Order struct {
	id       int
	customer string
	zone     int
	grams    int
	service  Service
	x, y     int
	note     string
	account  int
}

var (
	errMissing = errors.New("missing field")
	errNumber  = errors.New("bad number")
	errService = errors.New("bad service")
	errZone    = errors.New("bad zone")
)

type Reader struct {
	text string
	at   int
}

func (r *Reader) field() (string, error) {
	start, i := r.at, r.at
	for i < len(r.text) && r.text[i] != ';' && r.text[i] != '\n' {
		i++
	}
	r.at = i
	if i == start {
		return "", errMissing
	}
	if r.text[i] == ';' {
		r.at = i + 1
	}
	return r.text[start:i], nil
}

func (r *Reader) number(end byte) (int, error) {
	text, i, n := r.text, r.at, 0
	for i < len(text) && text[i] >= '0' && text[i] <= '9' {
		n = n*10 + int(text[i]-'0')
		i++
	}
	c := text[i]
	if i == r.at {
		if c == '\n' {
			return 0, errMissing
		}
		return 0, errNumber
	}
	r.at = i
	if c != end {
		return 0, errNumber
	}
	r.at = i + 1
	return n, nil
}

// weight reads kilograms with three decimals, in grams.
func (r *Reader) weight() (int, error) {
	whole, err := r.number('.')
	if err != nil {
		return 0, err
	}
	rest, err := r.number(';')
	return whole*1000 + rest, err
}

func (r *Reader) service() (Service, error) {
	name, err := r.field()
	if err != nil {
		return 0, err
	}
	switch name {
	case "standard":
		return Standard, nil
	case "express":
		return Express, nil
	case "night":
		return Night, nil
	case "bulk":
		return Bulk, nil
	}
	return 0, errService
}

// note reads the last field: the rest of the line, or a quoted text.
func (r *Reader) note() string {
	if r.text[r.at] != '"' {
		start := r.at
		r.at += strings.IndexByte(r.text[start:], '\n')
		return r.text[start:r.at]
	}
	var out strings.Builder
	out.Grow(32)
	r.at++
	for {
		n := strings.IndexByte(r.text[r.at:], '"')
		out.WriteString(r.text[r.at : r.at+n])
		r.at += n + 1
		if r.text[r.at] != '"' {
			return out.String()
		}
		out.WriteByte('"')
		r.at++
	}
}

func (r *Reader) order(o *Order) (err error) {
	if o.id, err = r.number(';'); err != nil {
		return err
	}
	if o.customer, err = r.field(); err != nil {
		return err
	}
	if o.zone, err = r.number(';'); err != nil {
		return err
	}
	if o.zone >= zones {
		return errZone
	}
	if o.grams, err = r.weight(); err != nil {
		return err
	}
	if o.service, err = r.service(); err != nil {
		return err
	}
	if o.x, err = r.number(';'); err != nil {
		return err
	}
	if o.y, err = r.number(';'); err != nil {
		return err
	}
	o.note = r.note()
	return nil
}

func parseOrders(text string, size int) []Order {
	orders := make([]Order, 0, size)
	var missing, numbers, badServices, badZones, grams, noted int
	r := Reader{text: text}
	for r.at < len(text) {
		var o Order
		switch r.order(&o) {
		case nil:
			grams += o.grams
			noted += len(o.note)
			orders = append(orders, o)
		case errMissing:
			missing++
		case errNumber:
			numbers++
		case errService:
			badServices++
		case errZone:
			badZones++
		}
		r.at += strings.IndexByte(text[r.at:], '\n') + 1
	}
	fmt.Println("parse", len(orders), missing, numbers, badServices, badZones, grams, noted)
	return orders
}

// ---------------------------------------------------------------- group

type Account struct {
	name          string
	index         int
	orders, grams int
	zones         uint64
}

type Lane struct {
	zone    int
	service Service
}

// tally sums the amount of every element under its key.
func tally[T any, K comparable](items []T, key func(*T) K, amount func(*T) int) map[K]int {
	sums := make(map[K]int)
	for i := range items {
		sums[key(&items[i])] += amount(&items[i])
	}
	return sums
}

func groupOrders(orders []Order) []*Account {
	var accounts []*Account
	byName := make(map[string]*Account)
	for i := range orders {
		o := &orders[i]
		a := byName[o.customer]
		if a == nil {
			a = &Account{name: o.customer, index: len(accounts)}
			byName[o.customer] = a
			accounts = append(accounts, a)
		}
		a.orders++
		a.grams += o.grams
		a.zones |= 1 << o.zone
		o.account = a.index
	}
	visited := 0
	for _, a := range accounts {
		visited += bits.OnesCount64(a.zones)
	}

	byZone := tally(orders, func(o *Order) int { return o.zone }, func(o *Order) int { return o.grams })
	top := 0
	for z := 0; z < zones; z++ {
		if byZone[z] > byZone[top] {
			top = z
		}
	}
	lanes := tally(orders, func(o *Order) Lane { return Lane{o.zone, o.service} }, func(*Order) int { return 1 })
	busiest := 0
	for _, n := range lanes {
		busiest = max(busiest, n)
	}

	counts := make(map[string]int)
	cells := make(map[int]struct{})
	for i := range orders {
		o := &orders[i]
		for w := range strings.SplitSeq(o.note, " ") {
			counts[w]++
		}
		cells[o.x/50*200+o.y/50] = struct{}{}
	}
	word, uses := "", 0
	for w, n := range counts {
		if n > uses || n == uses && w < word {
			word, uses = w, n
		}
	}
	fmt.Println("group", len(accounts), visited, top, byZone[top], len(lanes), busiest, len(counts), word, uses, len(cells))
	return accounts
}

// ---------------------------------------------------------------- price

// Rule says what becomes of a price in cents.
type Rule interface{ apply(o *Order, cents int) int }

type Base struct{ prices [4]int }
type Weight struct{ free, perKilo int }
type Distance struct{ x, y, per100 int }
type Surcharge struct{ zones [zones]int }
type Loyalty struct {
	accounts      []*Account
	from, percent int
}

func abs(n int) int { return max(n, -n) }

func (r *Base) apply(o *Order, cents int) int { return cents + r.prices[o.service] }
func (r *Weight) apply(o *Order, cents int) int {
	if o.grams > r.free {
		return cents + (o.grams-r.free)*r.perKilo/1000
	}
	return cents
}
func (r *Distance) apply(o *Order, cents int) int {
	return cents + (abs(o.x-r.x)+abs(o.y-r.y))*r.per100/100
}
func (r *Surcharge) apply(o *Order, cents int) int { return cents + r.zones[o.zone] }
func (r *Loyalty) apply(o *Order, cents int) int {
	if r.accounts[o.account].orders >= r.from {
		return cents - cents*r.percent/100
	}
	return cents
}

type Promotion func(o *Order, cents int) int

func everyNth(n, percent int) Promotion {
	return func(o *Order, cents int) int {
		if o.id%n == 0 {
			return cents - cents*percent/100
		}
		return cents
	}
}

func heavy(from, percent int) Promotion {
	return func(o *Order, cents int) int {
		if o.grams > from {
			return cents - cents*percent/100
		}
		return cents
	}
}

func roundUp(step int) Promotion {
	return func(_ *Order, cents int) int { return (cents + step - 1) / step * step }
}

// chain gives one promotion that does what first does, then second.
func chain(first, second Promotion) Promotion {
	return func(o *Order, cents int) int { return second(o, first(o, cents)) }
}

func priceOrders(orders []Order, accounts []*Account) []int {
	best := make([]int, len(orders))
	for i := range best {
		best[i] = 1 << 40
	}
	check := 0
	for t := 0; t < tariffs; t++ {
		var surcharges [zones]int
		for z := range surcharges {
			surcharges[z] = (z*37 + t*11) % 90
		}
		rules := []Rule{
			&Base{[4]int{400 + 10*t, 900 - 20*t, 1200 - 30*t, 300 + 15*t}},
			&Weight{1000 + 500*t, 80 + 5*t},
			&Distance{1400 * t, 10000 - 1400*t, 12 + t},
			&Surcharge{surcharges},
		}
		if t%2 == 1 {
			rules = append(rules, &Loyalty{accounts, 4 + t, 3 + t})
		}
		promotion := chain(chain(everyNth(7+t, 10), heavy(20000-500*t, 5)), roundUp(5))
		sum := 0
		for i := range orders {
			o := &orders[i]
			cents := 0
			for _, rule := range rules {
				cents = rule.apply(o, cents)
			}
			cents = promotion(o, cents)
			sum += cents
			best[i] = min(best[i], cents)
		}
		check = mix(check, sum)
	}
	total := 0
	for _, c := range best {
		total += c
	}
	fmt.Println("price", total, check)
	return best
}

// ---------------------------------------------------------------- sort

type Ranked struct{ zone, cents, id, at int }

type Load struct{ grams, id int }

// Heap is a binary heap whose first element is the one before puts first.
type Heap[T any] struct {
	before func(a, b T) bool
	items  []T
}

func (h *Heap[T]) push(item T) {
	h.items = append(h.items, item)
	i := len(h.items) - 1
	for i > 0 {
		up := (i - 1) / 2
		if !h.before(item, h.items[up]) {
			break
		}
		h.items[i] = h.items[up]
		i = up
	}
	h.items[i] = item
}

func (h *Heap[T]) pop() T {
	first := h.items[0]
	n := len(h.items) - 1
	last := h.items[n]
	h.items = h.items[:n]
	if n > 0 {
		i := 0
		for {
			child := 2*i + 1
			if child >= n {
				break
			}
			if child+1 < n && h.before(h.items[child+1], h.items[child]) {
				child++
			}
			if !h.before(h.items[child], last) {
				break
			}
			h.items[i] = h.items[child]
			i = child
		}
		h.items[i] = last
	}
	return first
}

// largest gives the k elements that before puts last, the first of them first.
func largest[T any](n, k int, item func(int) T, before func(a, b T) bool) []T {
	h := Heap[T]{before: before}
	for i := 0; i < n; i++ {
		v := item(i)
		if len(h.items) < k {
			h.push(v)
		} else if before(h.items[0], v) {
			h.pop()
			h.push(v)
		}
	}
	out := make([]T, 0, k)
	for len(h.items) > 0 {
		out = append(out, h.pop())
	}
	return out
}

func sortOrders(orders []Order, prices []int, accounts []*Account) []Ranked {
	ranked := make([]Ranked, len(orders))
	for i := range orders {
		ranked[i] = Ranked{orders[i].zone, prices[i], orders[i].id, i}
	}
	slices.SortFunc(ranked, func(a, b Ranked) int {
		if a.zone != b.zone {
			return a.zone - b.zone
		}
		if a.cents != b.cents {
			return b.cents - a.cents
		}
		return a.id - b.id
	})
	var check, names, heaviest, loyal int
	for i := range ranked {
		check = mix(check, ranked[i].id)
	}
	byName := slices.Clone(accounts)
	slices.SortFunc(byName, func(a, b *Account) int { return cmp.Compare(a.name, b.name) })
	for _, a := range byName {
		names = mix(names, a.index)
	}
	for _, l := range largest(len(orders), 1000,
		func(i int) Load { return Load{orders[i].grams, orders[i].id} },
		func(a, b Load) bool { return a.grams < b.grams || a.grams == b.grams && a.id < b.id }) {
		heaviest = mix(heaviest, l.id)
	}
	for _, a := range largest(len(accounts), 1000,
		func(i int) *Account { return accounts[i] },
		func(a, b *Account) bool { return a.grams < b.grams || a.grams == b.grams && a.index < b.index }) {
		loyal = mix(loyal, a.index)
	}
	fmt.Println("sort", check, names, heaviest, loyal)
	return ranked
}

// ---------------------------------------------------------------- index

type Node struct {
	key, at     int
	left, right *Node
}

func insert(root **Node, key, at int) int {
	depth, link := 1, root
	for *link != nil {
		if key < (*link).key {
			link = &(*link).left
		} else {
			link = &(*link).right
		}
		depth++
	}
	*link = &Node{key: key, at: at}
	return depth
}

func find(n *Node, key int) *Node {
	for n != nil && n.key != key {
		if key < n.key {
			n = n.left
		} else {
			n = n.right
		}
	}
	return n
}

func remove(root **Node, key int) bool {
	link := root
	for *link != nil && (*link).key != key {
		if key < (*link).key {
			link = &(*link).left
		} else {
			link = &(*link).right
		}
	}
	n := *link
	if n == nil {
		return false
	}
	if n.left != nil && n.right != nil {
		// The smallest of the right side takes this node's place.
		link = &n.right
		for (*link).left != nil {
			link = &(*link).left
		}
		least := *link
		n.key, n.at = least.key, least.at
		*link = least.right
	} else if n.left != nil {
		*link = n.left
	} else {
		*link = n.right
	}
	return true
}

func walk(n *Node, check int) int {
	if n == nil {
		return check
	}
	return walk(n.right, mix(walk(n.left, check), n.at))
}

func keyOf(id int) int { return id * 2654435761 % 4294967296 }

func indexOrders(orders []Order, size int) {
	var root *Node
	var depth, found, sum, removed int
	for i := range orders {
		depth = max(depth, insert(&root, keyOf(orders[i].id), i))
	}
	for q := 0; q < 2*size; q++ {
		if n := find(root, keyOf(q)); n != nil {
			found++
			sum += n.at
		}
	}
	for q := 0; q < size; q += 2 {
		if remove(&root, keyOf(q)) {
			removed++
		}
	}
	fmt.Println("index", depth, found, sum, removed, walk(root, 0))
}

// ---------------------------------------------------------------- route

type Stop struct{ x, y, id int }

type Tour struct{ millis, check int }

var hub = Stop{5000, 5000, 0}

func between(a, b Stop) float64 {
	dx, dy := a.x-b.x, a.y-b.y
	return math.Sqrt(float64(dx*dx + dy*dy))
}

// plan gives the tour of the stops from the hub and back: each time the
// nearest one next, then pairs of legs crossed over while that makes the
// tour shorter.
func plan(stops []Stop) Tour {
	n := len(stops)
	from := hub
	for i := range stops {
		best, least := i, 1<<62
		for j := i; j < n; j++ {
			dx, dy := stops[j].x-from.x, stops[j].y-from.y
			if d := dx*dx + dy*dy; d < least {
				least, best = d, j
			}
		}
		from = stops[best]
		stops[best] = stops[i]
		stops[i] = from
	}
	better := true
	for pass := 0; better && pass < 4; pass++ {
		better = false
		for i := 0; i < n-1; i++ {
			a, b := hub, stops[i]
			if i > 0 {
				a = stops[i-1]
			}
			ab := between(a, b)
			for j := i + 1; j < n; j++ {
				c, d := stops[j], hub
				if j+1 < n {
					d = stops[j+1]
				}
				if between(a, c)+between(b, d) < ab+between(c, d)-0.0000001 {
					slices.Reverse(stops[i : j+1])
					b = c
					ab = between(a, b)
					better = true
				}
			}
		}
	}
	length, check := 0.0, 0
	from = hub
	for _, s := range stops {
		length += between(from, s)
		check = mix(check, s.id)
		from = s
	}
	length += between(from, hub)
	return Tour{int(math.Floor(length * 1000)), check}
}

func routeOrders(orders []Order, ranked []Ranked) {
	stops := make([]Stop, len(ranked))
	var tours [][]Stop
	start := 0
	for i := range ranked {
		o := &orders[ranked[i].at]
		if i > start && (ranked[i].zone != ranked[start].zone || i-start == tourSize) {
			tours = append(tours, stops[start:i])
			start = i
		}
		stops[i] = Stop{o.x, o.y, o.id}
	}
	if start < len(stops) {
		tours = append(tours, stops[start:])
	}
	plans := make([]Tour, len(tours))
	var next atomic.Int64
	var workers sync.WaitGroup
	for range threads {
		workers.Go(func() {
			for {
				i := int(next.Add(1)) - 1
				if i >= len(tours) {
					return
				}
				plans[i] = plan(tours[i])
			}
		})
	}
	workers.Wait()
	millis, check := 0, 0
	for _, p := range plans {
		millis += p.millis
		check = mix(check, p.check)
	}
	fmt.Println("route", len(plans), millis, check)
}

// ---------------------------------------------------------------- track

type State int

const (
	Booked State = iota
	Loaded
	Moving
	Held
	Delivered
)

type Arrival struct {
	minutes   int
	delivered bool
}

type Depot struct {
	mu               sync.Mutex
	parcels, minutes int
}

func (d *Depot) pass(late int) {
	d.mu.Lock()
	d.parcels++
	d.minutes += late
	d.mu.Unlock()
}

// journey says what happens to a parcel in at most 24 scans.
func journey(id int) Arrival {
	dice, state, minutes := Dice{id + 1}, Booked, 0
	for k := 0; k < 24 && state != Delivered; k++ {
		roll := dice.next(240)
		event := roll % 4
		minutes += roll / 4
		switch state {
		case Booked:
			if event != 0 {
				state = Loaded
			}
		case Loaded:
			if event == 1 {
				state = Held
			} else {
				state = Moving
			}
		case Moving:
			if event == 3 {
				state = Held
			} else if event == 2 {
				state = Delivered
			}
		case Held:
			minutes += 30
			state = Moving
		}
	}
	return Arrival{minutes, state == Delivered}
}

func trackOrders(orders []Order) {
	var stations [depots]Depot
	arrivals := make(chan Arrival, 1024)
	go func() {
		for i := range orders {
			id, depot := orders[i].id, &stations[orders[i].zone%depots]
			go func() {
				a := journey(id)
				depot.pass(a.minutes)
				arrivals <- a
			}()
		}
	}()
	var minutes, longest, delivered, spread, check int
	var hours [64]int
	for range orders {
		a := <-arrivals
		minutes += a.minutes
		longest = max(longest, a.minutes)
		if a.delivered {
			delivered++
		}
		hours[a.minutes/60]++
	}
	for _, n := range hours {
		spread = mix(spread, n)
	}
	for i := range stations {
		check = mix(check, stations[i].parcels*1000003+stations[i].minutes)
	}
	fmt.Println("track", minutes, longest, delivered, spread, check)
}

// ---------------------------------------------------------------- report

// Json is one of the five kinds of value below.
type Json interface{ write(out []byte) []byte }

type Flag bool
type Number int
type Text string
type Array []Json
type Object []Field
type Field struct {
	key  string
	item Json
}

func writeText(s string, out []byte) []byte {
	out = append(out, '"')
	start := 0
	for i := 0; i < len(s); i++ {
		if s[i] == '"' || s[i] == '\\' {
			out = append(append(out, s[start:i]...), '\\')
			start = i
		}
	}
	return append(append(out, s[start:]...), '"')
}

func (v Flag) write(out []byte) []byte   { return strconv.AppendBool(out, bool(v)) }
func (v Number) write(out []byte) []byte { return strconv.AppendInt(out, int64(v), 10) }
func (v Text) write(out []byte) []byte   { return writeText(string(v), out) }
func (v Array) write(out []byte) []byte {
	out = append(out, '[')
	for i, item := range v {
		if i > 0 {
			out = append(out, ',')
		}
		out = item.write(out)
	}
	return append(out, ']')
}
func (v Object) write(out []byte) []byte {
	out = append(out, '{')
	for i := range v {
		if i > 0 {
			out = append(out, ',')
		}
		out = v[i].item.write(append(writeText(v[i].key, out), ':'))
	}
	return append(out, '}')
}

type JsonReader struct {
	text string
	at   int
}

func (r *JsonReader) peek() byte {
	if r.at < len(r.text) {
		return r.text[r.at]
	}
	return 0
}

func (r *JsonReader) bad() error { return fmt.Errorf("not JSON at byte %d", r.at) }

func (r *JsonReader) expect(c byte) error {
	if r.peek() != c {
		return r.bad()
	}
	r.at++
	return nil
}

func (r *JsonReader) string() (string, error) {
	if err := r.expect('"'); err != nil {
		return "", err
	}
	start := r.at
	for r.peek() != '"' && r.peek() != '\\' {
		if r.at >= len(r.text) {
			return "", r.bad()
		}
		r.at++
	}
	if r.text[r.at] == '"' {
		r.at++
		return r.text[start : r.at-1], nil
	}
	out := make([]byte, 0, 32)
	for r.peek() != '"' {
		if r.at >= len(r.text) {
			return "", r.bad()
		}
		if r.text[r.at] == '\\' {
			out = append(out, r.text[start:r.at]...)
			r.at++
			start = r.at
		}
		r.at++
	}
	out = append(out, r.text[start:r.at]...)
	r.at++
	return string(out), nil
}

func (r *JsonReader) value() (Json, error) {
	switch c := r.peek(); c {
	case '{':
		r.at++
		var fields Object
		for {
			key, err := r.string()
			if err != nil {
				return nil, err
			}
			if err := r.expect(':'); err != nil {
				return nil, err
			}
			item, err := r.value()
			if err != nil {
				return nil, err
			}
			fields = append(fields, Field{key, item})
			if r.peek() != ',' {
				break
			}
			r.at++
		}
		return fields, r.expect('}')
	case '[':
		r.at++
		var items Array
		if r.peek() != ']' {
			for {
				item, err := r.value()
				if err != nil {
					return nil, err
				}
				items = append(items, item)
				if r.peek() != ',' {
					break
				}
				r.at++
			}
		}
		return items, r.expect(']')
	case '"':
		s, err := r.string()
		return Text(s), err
	case 't', 'f':
		word := "true"
		if c == 'f' {
			word = "false"
		}
		if !strings.HasPrefix(r.text[r.at:], word) {
			return nil, r.bad()
		}
		r.at += len(word)
		return Flag(c == 't'), nil
	}
	start, n := r.at, 0
	for r.peek() >= '0' && r.peek() <= '9' {
		n = n*10 + int(r.peek()-'0')
		r.at++
	}
	if r.at == start {
		return nil, r.bad()
	}
	return Number(n), nil
}

type Totals struct{ values, numbers, texts, flags int }

func (t *Totals) count(v Json) {
	t.values++
	switch v := v.(type) {
	case Flag:
		if v {
			t.flags++
		}
	case Number:
		t.numbers += int(v)
	case Text:
		t.texts += len(v)
	case Array:
		for _, item := range v {
			t.count(item)
		}
	case Object:
		for i := range v {
			t.count(v[i].item)
		}
	}
}

func reportOrders(orders []Order, ranked []Ranked) error {
	var all, parcels Array
	cents := 0
	for i := range ranked {
		r := &ranked[i]
		o := &orders[r.at]
		cents += r.cents
		if len(parcels) < listed {
			parcels = append(parcels, Object{
				{"id", Number(o.id)},
				{"customer", Text(o.customer)},
				{"cents", Number(r.cents)},
				{"heavy", Flag(o.grams > 20000)},
				{"note", Text(o.note)},
			})
		}
		if i+1 == len(ranked) || ranked[i+1].zone != r.zone {
			all = append(all, Object{{"zone", Number(r.zone)}, {"cents", Number(cents)}, {"parcels", parcels}})
			parcels, cents = nil, 0
		}
	}
	if err := os.WriteFile(report, all.write(nil), 0o644); err != nil {
		return err
	}
	text, err := os.ReadFile(report)
	if err != nil {
		return err
	}
	if err := os.Remove(report); err != nil {
		return err
	}
	tree, err := (&JsonReader{text: string(text)}).value()
	if err != nil {
		return err
	}
	var t Totals
	t.count(tree)
	fmt.Println("report", len(text), t.values, t.numbers, t.texts, t.flags)
	return nil
}

// ----------------------------------------------------------------

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	last := time.Now()
	lap := func(step string) {
		now := time.Now()
		fmt.Fprintln(os.Stderr, step, now.Sub(last).Microseconds())
		last = now
	}
	text := writeOrders(size)
	fmt.Println("write", len(text))
	lap("write")
	orders := parseOrders(text, size)
	lap("parse")
	accounts := groupOrders(orders)
	lap("group")
	prices := priceOrders(orders, accounts)
	lap("price")
	ranked := sortOrders(orders, prices, accounts)
	lap("sort")
	indexOrders(orders, size)
	lap("index")
	routeOrders(orders, ranked)
	lap("route")
	trackOrders(orders)
	lap("track")
	if err := reportOrders(orders, ranked); err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
	lap("report")
}
