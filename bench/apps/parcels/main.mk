// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in Mk: the nine steps of main.dovy. Lists and maps live in the
// program's arena, which is how Mk keeps them; the nodes of the search tree
// are boxes, each allocated and freed on its own. Mk has no closures, so a
// promotion is a value behind an interface, as a pricing rule is. A task
// runs on one of the carrier threads, one per core: four long ones plan the
// tours, and one short one follows each parcel.

import std.derive
import std.dyn
import std.fs
import std.math
import std.time

const Zones = 64
const Tariffs = 8
const TourSize = 100
const Threads = 4
const Depots = 16
const Listed = 1000
const Mod = 1000000007
const ReportFile = "parcels.json"

const Families: [32]str = [
    "amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
    "inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
    "quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
    "yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
]

enum Service: u8 {
    Standard
    Express
    Night
    Bulk
}

gen derive.Eq(Service)
gen derive.Hash(Service)

const ServiceNames: [4]str = ["standard", "express", "night", "bulk"]

// Numbers from a Lehmer generator, the same in every language.
struct Dice {
    state: int
}

Dice.Next(mut self, n: int): int {
    self.state = self.state * 48271 % 2147483647
    return self.state % n
}

Mix(check: int, n: int): int {
    return (check * 31 + n) % Mod
}

// ---------------------------------------------------------------- write

// Adds a number in decimal, its last digit first and then turned round.
PutNumber(out: mut List[u8], number: int): OutOfMemory!void {
    var digits: [20]u8 = [0; 20]
    var at := 20
    var n := number
    for {
        at -= 1
        digits[at] = b'0' + Trunc[u8](n % 10)
        n /= 10
        if n == 0 { break }
    }
    try out.Extend(digits[at..])
}

PutText(out: mut List[u8], s: str): OutOfMemory!void {
    try out.Extend(s.AsBytes())
}

WriteOrders(a: &Arena, size: int): OutOfMemory|Utf8Error!str from a {
    customers := size / 256 + 1
    var out := try List[u8].WithCapacity(a, size * 72 + 64)
    var dice := Dice(state: 1)
    for id in 0..size {
        family := Families[dice.Next(32)]
        number := dice.Next(customers)
        zone := dice.Next(Zones)
        grams := 100 + dice.Next(29900)
        service := ServiceNames[dice.Next(4)]
        x := dice.Next(10000)
        y := dice.Next(10000)
        first := Families[dice.Next(32)]
        second := Families[dice.Next(32)]
        box := dice.Next(1000)
        quoted := dice.Next(8) == 0
        damage := dice.Next(40)
        try PutNumber(mut out, id)
        try out.Push(b';')
        try PutText(mut out, family)
        try out.Push(b'-')
        try PutNumber(mut out, number)
        try out.Push(b';')
        try PutNumber(mut out, if damage == 3 { zone + Zones } else { zone })
        try out.Push(b';')
        try PutNumber(mut out, grams / 1000)
        try out.Push(if damage == 1 { b'x' } else { b'.' })
        try out.Push(b'0' + Trunc[u8](grams / 100 % 10))
        try out.Push(b'0' + Trunc[u8](grams / 10 % 10))
        try out.Push(b'0' + Trunc[u8](grams % 10))
        try out.Push(b';')
        try PutText(mut out, if damage == 2 { "rocket" } else { service })
        if damage != 0 {
            try out.Push(b';')
            try PutNumber(mut out, x)
            try out.Push(b';')
            try PutNumber(mut out, y)
            try PutText(mut out, if quoted { ";\"" } else { ";" })
            try PutText(mut out, first)
            try PutText(mut out, if quoted { " \"\"" } else { " " })
            try PutText(mut out, second)
            try PutText(mut out, if quoted { "\"\"; box" } else { " box" })
            try PutNumber(mut out, box)
            if quoted { try out.Push(b'"') }
        }
        try out.Push(b'\n')
    }
    return try str.From(out.Done()[..])
}

// ---------------------------------------------------------------- parse

struct Order {
    customer: str
    note: str
    id: int
    zone: int
    grams: int
    x: int
    y: int
    account: int
    service: Service
}

error Missing
error BadNumber
error BadService
error BadZone

type Damage = Missing | BadNumber | BadService | BadZone

struct OrderReader {
    text: str
    at: int
}

OrderReader.Field(mut self): Damage!str from self.text {
    text := self.text
    start := self.at
    var i := start
    for text.Byte(i) != b';' && text.Byte(i) != b'\n' {
        i += 1
    }
    self.at = i
    if i == start { fail Missing }
    if text.Byte(i) == b';' { self.at = i + 1 }
    return text[start..i]
}

OrderReader.Number(mut self, end: u8): Damage!int {
    text := self.text
    var i := self.at
    var n := 0
    for text.Byte(i) >= b'0' && text.Byte(i) <= b'9' {
        n = n * 10 + int(text.Byte(i) - b'0')
        i += 1
    }
    c := text.Byte(i)
    if i == self.at {
        if c == b'\n' { fail Missing }
        fail BadNumber
    }
    self.at = i
    if c != end { fail BadNumber }
    self.at = i + 1
    return n
}

// The last field: the rest of the line, or a quoted text, which is copied
// without its doubled quotes.
OrderReader.Note(mut self, a: &Arena): OutOfMemory!str from a, self.text {
    text := self.text
    start := self.at
    if text.Byte(start) != b'"' {
        for text.Byte(self.at) != b'\n' {
            self.at += 1
        }
        return text[start..self.at]
    }
    var out := Text.New(a)
    var from_here := start + 1
    var i := start + 1
    for {
        if text.Byte(i) == b'"' {
            try out.Push(text[from_here..i])
            i += 1
            if text.Byte(i) != b'"' { break }
            from_here = i
        }
        i += 1
    }
    self.at = i
    return out.Done()
}

OrderReader.Order(mut self, a: &Arena): Damage|OutOfMemory!Order from a, self.text {
    id := try self.Number(b';')
    customer := try self.Field()
    zone := try self.Number(b';')
    if zone >= Zones { fail BadZone }
    grams := try self.Number(b'.') * 1000 + try self.Number(b';')
    service := match try self.Field() {
        "standard" { Service.Standard }
        "express" { Service.Express }
        "night" { Service.Night }
        "bulk" { Service.Bulk }
        _ { fail BadService }
    }
    x := try self.Number(b';')
    y := try self.Number(b';')
    note := try self.Note(a)
    return Order(customer, note, id, zone, grams, x, y, account: 0, service)
}

ParseOrders(sys: &System, a: &Arena, text: str into a, size: int): OutOfMemory|WriteError!mut []Order from a {
    var orders := try List[Order].WithCapacity(a, size)
    var missing := 0
    var numbers := 0
    var services := 0
    var zones := 0
    var grams := 0
    var noted := 0
    var r := OrderReader(text, at: 0)
    for r.at < text.Len() {
        match r.Order(a) {
            ok(o) {
                grams += o.grams
                noted += o.note.Len()
                try orders.Push(o)
            }
            err(Missing) { missing += 1 }
            err(BadNumber) { numbers += 1 }
            err(BadService) { services += 1 }
            err(BadZone) { zones += 1 }
            err(OutOfMemory) { fail OutOfMemory }
        }
        for text.Byte(r.at) != b'\n' {
            r.at += 1
        }
        r.at += 1
    }
    try sys.Print("parse {n} {missing} {numbers} {services} {zones} {grams} {noted}\n", (n: orders.Len(), missing, numbers, services, zones, grams, noted))
    return orders.Done()
}

// ---------------------------------------------------------------- group

struct Account {
    name: str
    index: int
    orders: int
    grams: int
    zones: u64
}

struct Lane {
    zone: int
    service: Service
}

gen derive.Eq(Lane)
gen derive.Hash(Lane)

// Sums the amount of every element under its key.
Tally[T, K: Hash + Eq + Plain](sums: mut Map[K, int], items: []T, const key: fn(&T): K, const amount: fn(&T): int): OutOfMemory!void {
    for i in 0..items.Len() {
        n := try sums.Ensure(key(&items[i]), 0)
        *n += amount(&items[i])
    }
}

ValueOr(m: &Map[int, int], key: int): int {
    if n := m.Get(&key) { return *n }
    return 0
}

GroupOrders(sys: &System, a: &Arena, orders: mut []Order): OutOfMemory|WriteError!mut []Account from a *orders into a {
    var accounts := List[Account].New(a)
    var by_name := Map[str, int].New(a)
    for o in mut orders {
        next := accounts.Len()
        index := *try by_name.Ensure(o.customer, next)
        if index == next {
            try accounts.Push(Account(name: o.customer, index, orders: 0, grams: 0, zones: 0))
        }
        o.account = index
        mine := mut accounts[index]
        mine.orders += 1
        mine.grams += o.grams
        mine.zones |= u64(1) << Cast[uint](o.zone)
    }
    var visited := 0
    for mine in &accounts {
        visited += math.OnesCount64(mine.zones)
    }

    // The two sums go at the end of the step, with an arena of their own.
    var scratch := try Arena.New(sys.heap)
    defer scratch.Free()
    var zones := Map[int, int].New(&scratch)
    try Tally(mut zones, orders[..], fn(o: &Order): int { return o.zone }, fn(o: &Order): int { return o.grams })
    var top := 0
    for z in 0..Zones {
        if ValueOr(&zones, z) > ValueOr(&zones, top) { top = z }
    }
    var lanes := Map[Lane, int].New(&scratch)
    try Tally(
        mut lanes, orders[..],
        fn(o: &Order): Lane { return Lane(zone: o.zone, service: o.service) },
        fn(o: &Order): int { return 1 },
    )
    var busiest := 0
    for (key: _, value) in lanes.Iter() {
        busiest = math.Max(busiest, *value)
    }

    var word_uses := Map[str, int].New(a)
    var cells := Set[int].New(a)
    for o in orders {
        for w in o.note.Split(" ") {
            n := try word_uses.Ensure(w, 0)
            *n += 1
        }
        _ = try cells.Add(o.x / 50 * 200 + o.y / 50)
    }
    var word := ""
    var uses := 0
    for (key, value) in word_uses.Iter() {
        if *value > uses || (*value == uses && *key < word) {
            word = *key
            uses = *value
        }
    }
    try sys.Print("group {n} {visited} {top} {grams} {lane_count} {busiest} {distinct} {word} {uses} {places}\n", (
        n: accounts.Len(), visited, top, grams: ValueOr(&zones, top), lane_count: lanes.Len(), busiest,
        distinct: word_uses.Len(), word, uses, places: cells.Len(),
    ))
    return accounts.Done()
}

// ---------------------------------------------------------------- price

// What a rule or a promotion makes of a price in cents.
interface Step {
    Apply(&self, o: &Order, cents: int): int
}

gen dyn.OfShared(Step)

struct Base {
    prices: [4]int
}

impl Step for Base {
    Apply(&self, o: &Order, cents: int): int {
        return cents + self.prices[Cast[int](o.service)]
    }
}

struct Weight {
    free: int
    per_kilo: int
}

impl Step for Weight {
    Apply(&self, o: &Order, cents: int): int {
        return if o.grams > self.free { cents + (o.grams - self.free) * self.per_kilo / 1000 } else { cents }
    }
}

AbsInt(n: int): int {
    return if n < 0 { -n } else { n }
}

struct Distance {
    x: int
    y: int
    per100: int
}

impl Step for Distance {
    Apply(&self, o: &Order, cents: int): int {
        return cents + (AbsInt(o.x - self.x) + AbsInt(o.y - self.y)) * self.per100 / 100
    }
}

struct Surcharge {
    zones: [Zones]int
}

impl Step for Surcharge {
    Apply(&self, o: &Order, cents: int): int {
        return cents + self.zones[o.zone]
    }
}

plain view struct Loyalty {
    accounts: []Account
    least: int
    percent: int
}

impl Step for Loyalty {
    Apply(&self, o: &Order, cents: int): int {
        return if self.accounts[o.account].orders >= self.least { cents - cents * self.percent / 100 } else { cents }
    }
}

struct EveryNth {
    n: int
    percent: int
}

impl Step for EveryNth {
    Apply(&self, o: &Order, cents: int): int {
        return if o.id % self.n == 0 { cents - cents * self.percent / 100 } else { cents }
    }
}

struct Heavy {
    least: int
    percent: int
}

impl Step for Heavy {
    Apply(&self, o: &Order, cents: int): int {
        return if o.grams > self.least { cents - cents * self.percent / 100 } else { cents }
    }
}

struct RoundUp {
    step: int
}

impl Step for RoundUp {
    Apply(&self, o: &Order, cents: int): int {
        return (cents + self.step - 1) / self.step * self.step
    }
}

// One promotion that does what `first` does, then `second`.
plain view struct Chain {
    first: StepDynShared
    second: StepDynShared
}

impl Step for Chain {
    Apply(&self, o: &Order, cents: int): int {
        return self.second.Apply(o, self.first.Apply(o, cents))
    }
}

PriceAll(orders: []Order, rules: []StepDynShared, promotion: StepDynShared, best: mut []int): int {
    var sum := 0
    for i in 0..orders.Len() {
        o := &orders[i]
        var cents := 0
        for rule in rules {
            cents = rule.Apply(o, cents)
        }
        cents = promotion.Apply(o, cents)
        sum += cents
        best[i] = math.Min(best[i], cents)
    }
    return sum
}

PriceOrders(sys: &System, a: &Arena, orders: []Order, accounts: []Account): OutOfMemory|WriteError!mut []int from a {
    var best := try a.Slice[int](orders.Len())
    for i in 0..best.Len() {
        best[i] = 1 << 40
    }
    var check := 0
    for t in 0..Tariffs {
        var zones: [Zones]int = [0; Zones]
        for z in 0..Zones {
            zones[z] = (z * 37 + t * 11) % 90
        }
        base := Base(prices: [400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t])
        weight := Weight(free: 1000 + 500 * t, per_kilo: 80 + 5 * t)
        distance := Distance(x: 1400 * t, y: 10000 - 1400 * t, per100: 12 + t)
        surcharge := Surcharge(zones)
        loyalty := Loyalty(accounts, least: 4 + t, percent: 3 + t)
        rules := [
            StepDynShared.Of(&base), StepDynShared.Of(&weight), StepDynShared.Of(&distance),
            StepDynShared.Of(&surcharge), StepDynShared.Of(&loyalty),
        ]
        every := EveryNth(n: 7 + t, percent: 10)
        heavy := Heavy(least: 20000 - 500 * t, percent: 5)
        round_up := RoundUp(step: 5)
        both := Chain(first: StepDynShared.Of(&every), second: StepDynShared.Of(&heavy))
        all := Chain(first: StepDynShared.Of(&both), second: StepDynShared.Of(&round_up))
        check = Mix(check, PriceAll(orders, rules[..4 + t % 2], StepDynShared.Of(&all), mut *best))
    }
    var total := 0
    for cents in &best {
        total += *cents
    }
    try sys.Print("price {total} {check}\n")
    return best
}

// ---------------------------------------------------------------- sort

struct Ranked {
    zone: int
    cents: int
    id: int
    at: int
}

struct Load {
    grams: int
    id: int
}

impl Ord for Load {
    Less(&self, other: &Load): bool {
        return self.grams < other.grams || (self.grams == other.grams && self.id < other.id)
    }
}

// An account, ordered by its grams.
plain view struct Loyal {
    account: &Account
}

impl Ord for Loyal {
    Less(&self, other: &Loyal): bool {
        (x, y) := (x: self.account, y: other.account)
        return x.grams < y.grams || (x.grams == y.grams && x.index < y.index)
    }
}

// A binary heap whose first element is the least.
struct MinHeap[T: Ord + Plain] {
    items: List[T]
}

MinHeap[T].Push(mut self, item: T into self): OutOfMemory!void {
    try self.items.Push(item)
    var i := self.items.Len() - 1
    for i > 0 {
        up := (i - 1) / 2
        if !self.items[i].Less(&self.items[up]) { break }
        self.items.Swap(i, up)
        i = up
    }
}

// Takes the first element out.
MinHeap[T].Drop(mut self) {
    n := self.items.Len() - 1
    self.items.Swap(0, n)
    self.items.Truncate(n)
    var i := 0
    for {
        var child := 2 * i + 1
        if child >= n { break }
        if child + 1 < n && self.items[child + 1].Less(&self.items[child]) { child += 1 }
        if !self.items[child].Less(&self.items[i]) { break }
        self.items.Swap(i, child)
        i = child
    }
}

// Keeps the k largest elements it is offered.
MinHeap[T].Offer(mut self, k: int, item: T into self): OutOfMemory!void {
    if self.items.Len() < k {
        try self.Push(item)
    } else if self.items[0].Less(&item) {
        self.Drop()
        try self.Push(item)
    }
}

SortOrders(sys: &System, a: &Arena, orders: []Order, prices: []int, accounts: []Account into a): OutOfMemory|WriteError!mut []Ranked from a {
    var ranked := try List[Ranked].WithCapacity(a, orders.Len())
    for i in 0..orders.Len() {
        try ranked.Push(Ranked(zone: orders[i].zone, cents: prices[i], id: orders[i].id, at: i))
    }
    ranked.Sort(fn(x: &Ranked, y: &Ranked): bool {
        if x.zone != y.zone { return x.zone < y.zone }
        if x.cents != y.cents { return x.cents > y.cents }
        return x.id < y.id
    })
    var check := 0
    for r in &ranked {
        check = Mix(check, r.id)
    }
    var by_name := List[&Account].New(a)
    for i in 0..accounts.Len() {
        try by_name.Push(&accounts[i])
    }
    by_name.Sort(fn(x: &&Account, y: &&Account): bool { return x.name < y.name })
    var names := 0
    for mine in &by_name {
        names = Mix(names, mine.index)
    }
    var loads := MinHeap[Load](items: List[Load].New(a))
    for i in 0..orders.Len() {
        try loads.Offer(1000, Load(grams: orders[i].grams, id: orders[i].id))
    }
    var heaviest := 0
    for loads.items.Len() > 0 {
        heaviest = Mix(heaviest, loads.items[0].id)
        loads.Drop()
    }
    var best := MinHeap[Loyal](items: List[Loyal].New(a))
    for i in 0..accounts.Len() {
        try best.Offer(1000, Loyal(account: &accounts[i]))
    }
    var loyal := 0
    for best.items.Len() > 0 {
        loyal = Mix(loyal, best.items[0].account.index)
        best.Drop()
    }
    try sys.Print("sort {check} {names} {heaviest} {loyal}\n")
    return ranked.Done()
}

// ---------------------------------------------------------------- index

linear struct Node {
    key: int
    at: int
    left: ?Box[Node]
    right: ?Box[Node]
}

NewNode(a: &Alloc, key: int, at: int): OutOfMemory!Box[Node] from a {
    node := Node(key, at, left: none, right: none)
    onerr FreeNode(a, node)
    return try Box[Node].New(a, node)
}

FreeNode(a: &Alloc, node: Node) {
    Node(key: _, at: _, left, right) := node
    FreeTree(a, left)
    FreeTree(a, right)
}

// Adds a node and gives its depth.
Insert(a: &Alloc, root: mut ?Box[Node], key: int, at: int): OutOfMemory!int {
    var depth := 1
    var link := root
    for n := mut *link {
        node := n.Mut()
        link = if key < node.key { mut node.left } else { mut node.right }
        depth += 1
    }
    leaf := try NewNode(a, key, at)
    FreeTree(a, Replace(mut *link, some(leaf)))
    return depth
}

Find(root: &?Box[Node], key: int): ?&Node {
    var link := root
    for n := &*link {
        node := n.Ref()
        if node.key == key { return some(node) }
        link = if key < node.key { &node.left } else { &node.right }
    }
    return none
}

FreeTree(a: &Alloc, tree: ?Box[Node]) {
    if n := tree { FreeNode(a, n.Take(a)) }
}

// Takes the node of a link out and frees it: its place goes to its only
// child, or to nothing.
Unlink(a: &Alloc, link: mut ?Box[Node]): (key: int, at: int) {
    Node(key, at, left, right) := Replace(mut *link, none).Must().Take(a)
    if l := left {
        FreeTree(a, Replace(mut *link, some(l)))
        FreeTree(a, right)
    } else {
        FreeTree(a, Replace(mut *link, right))
    }
    return (key, at)
}

Remove(a: &Alloc, root: mut ?Box[Node], key: int): bool {
    var link := root
    for n := mut *link {
        node := n.Mut()
        if node.key == key { break }
        link = if key < node.key { mut node.left } else { mut node.right }
    }
    if n := mut *link {
        node := n.Mut()
        if node.left.IsSome() && node.right.IsSome() {
            // The smallest of the right side takes this node's place.
            moved := RemoveLeast(a, mut node.right)
            node.key = moved.key
            node.at = moved.at
            return true
        }
    } else {
        return false
    }
    _ = Unlink(a, link)
    return true
}

RemoveLeast(a: &Alloc, tree: mut ?Box[Node]): (key: int, at: int) {
    var link := tree
    for n := mut *link {
        node := n.Mut()
        if node.left.IsNone() { break }
        link = mut node.left
    }
    return Unlink(a, link)
}

Walk(link: &?Box[Node], check: int): int {
    if n := &*link {
        node := n.Ref()
        return Walk(&node.right, Mix(Walk(&node.left, check), node.at))
    }
    return check
}

KeyOf(id: int): int {
    return id * 2654435761 % 4294967296
}

IndexOrders(sys: &System, orders: []Order, size: int): OutOfMemory|WriteError!void {
    a := sys.heap.Alloc()
    var root: ?Box[Node] = none
    defer FreeTree(a, root)
    var depth := 0
    for i in 0..orders.Len() {
        depth = math.Max(depth, try Insert(a, mut root, KeyOf(orders[i].id), i))
    }
    var found := 0
    var sum := 0
    for q in 0..2 * size {
        if n := Find(&root, KeyOf(q)) {
            found += 1
            sum += n.at
        }
    }
    var removed := 0
    for half in 0..(size + 1) / 2 {
        if Remove(a, mut root, KeyOf(2 * half)) { removed += 1 }
    }
    try sys.Print("index {depth} {found} {sum} {removed} {check}\n", (depth, found, sum, removed, check: Walk(&root, 0)))
}

// ---------------------------------------------------------------- route

struct Stop {
    x: i32
    y: i32
    id: int
}

struct Tour {
    millis: int
    check: int
}

const Hub = Stop(x: 5000, y: 5000, id: 0)

Between(a: Stop, b: Stop): f64 {
    dx := a.x - b.x
    dy := a.y - b.y
    return math.Sqrt(f64(dx * dx + dy * dy))
}

// The stops from the hub and back: each time the nearest one next, then
// pairs of legs crossed over while that makes the tour shorter.
Plan(stops: mut []Stop): Tour {
    n := stops.Len()
    var here := Hub
    for i in 0..n {
        var best := i
        var least: i32 = 2147483647
        for j in i..n {
            dx := stops[j].x - here.x
            dy := stops[j].y - here.y
            d := dx * dx + dy * dy
            if d < least {
                least = d
                best = j
            }
        }
        stops.Swap(i, best)
        here = stops[i]
    }
    var better := true
    for _ in 0..4 {
        if !better { break }
        better = false
        for i in 0..n - 1 {
            a := if i == 0 { Hub } else { stops[i - 1] }
            var b := stops[i]
            var ab := Between(a, b)
            for j in i + 1..n {
                c := stops[j]
                d := if j + 1 == n { Hub } else { stops[j + 1] }
                if Between(a, c) + Between(b, d) < ab + Between(c, d) - 0.0000001 {
                    (mut stops[i..j + 1]).Reverse()
                    b = c
                    ab = Between(a, b)
                    better = true
                }
            }
        }
    }
    var length := 0.0
    var check := 0
    here = Hub
    for s in stops {
        length += Between(here, s)
        check = Mix(check, s.id)
        here = s
    }
    length += Between(here, Hub)
    return Tour(millis: Cast[int](math.Floor(length * 1000.0)), check)
}

// One tour to plan: its stops, and where its result goes.
mut view struct Job {
    stops: mut []Stop
    out: mut Tour
}

Planner(jobs: &Chan[Job]) {
    for {
        found := jobs.TryRecv() else { return }
        job := found else { return }
        *job.out = Plan(mut *job.stops)
    }
}

// The tours wait in a channel, from which each task takes the next.
PlanAll(sys: &System, stops: mut []Stop, lengths: []int, plans: mut []Tour): OutOfMemory!void {
    a := sys.heap.Alloc()
    jobs := try Chan[Job].New(a, math.Max(1, lengths.Len()))
    defer jobs.Free(a)
    var rest := stops
    var k := 0
    for out in mut plans {
        (left, right) := rest.SplitAt(lengths[k])
        k += 1
        rest = right
        _ = jobs.TrySend(Job(stops: left, out)) else { none }
    }
    scope s := sys.io.Scope() {
        for _ in 0..Threads {
            s.go Planner(&jobs)
        }
    }
}

RouteOrders(sys: &System, a: &Arena, orders: []Order, ranked: []Ranked): OutOfMemory|WriteError!void {
    n := ranked.Len()
    var stops := try List[Stop].WithCapacity(a, n)
    var lengths := List[int].New(a)
    var start := 0
    for i in 0..n {
        o := &orders[ranked[i].at]
        try stops.Push(Stop(x: Cast[i32](o.x), y: Cast[i32](o.y), id: o.id))
        if i + 1 == n || ranked[i + 1].zone != ranked[start].zone || i + 1 - start == TourSize {
            try lengths.Push(i + 1 - start)
            start = i + 1
        }
    }
    var plans := try a.Slice[Tour](lengths.Len())
    try PlanAll(sys, stops.Done(), lengths.Items(), mut *plans)
    var millis := 0
    var check := 0
    for p in &plans {
        millis += p.millis
        check = Mix(check, p.check)
    }
    try sys.Print("route {n} {millis} {check}\n", (n: plans.Len(), millis, check))
}

// ---------------------------------------------------------------- track

enum State {
    Booked
    Loaded
    Moving
    Held
    Delivered
}

struct Arrival {
    minutes: int
    delivered: bool
}

struct Depot {
    parcels: int
    minutes: int
}

// What happens to a parcel in at most 24 scans.
Journey(id: int): Arrival {
    var dice := Dice(state: id + 1)
    var state := State.Booked
    var minutes := 0
    for _ in 0..24 {
        roll := dice.Next(240)
        event := roll % 4
        minutes += roll / 4
        match state {
            .Booked {
                if event != 0 { state = .Loaded }
            }
            .Loaded { state = if event == 1 { .Held } else { .Moving } }
            .Moving {
                if event == 3 { state = .Held }
                if event == 2 { return Arrival(minutes, delivered: true) }
            }
            .Held {
                minutes += 30
                state = .Moving
            }
            .Delivered { break }
        }
    }
    return Arrival(minutes, delivered: false)
}

Track(io: Io, id: int, depot: &Mutex[Depot], arrivals: &Chan[Arrival]) {
    arrival := Journey(id)
    {
        var g := depot.Lock(io) else { return }
        defer g.Unlock()
        d := g.Mut()
        d.parcels += 1
        d.minutes += arrival.minutes
    }
    arrivals.Send(io, arrival) else { return }
}

TrackAll(io: Io, orders: []Order, depots: []Mutex[Depot], arrivals: &Chan[Arrival]) {
    scope s := io.Scope() {
        for i in 0..orders.Len() {
            s.go Track(io, orders[i].id, &depots[orders[i].zone % Depots], arrivals)
        }
    }
}

TrackOrders(sys: &System, a: &Arena, orders: []Order): OutOfMemory|Canceled|WriteError!void {
    ha := sys.heap.Alloc()
    arrivals := try Chan[Arrival].New(ha, 1024)
    defer arrivals.Free(ha)
    var depots := List[Mutex[Depot]].New(a)
    for _ in 0..Depots {
        try depots.Push(Mutex[Depot].New(Depot(parcels: 0, minutes: 0)))
    }
    var minutes := 0
    var longest := 0
    var delivered := 0
    var hours: [64]int = [0; 64]
    scope s := sys.io.Scope() {
        s.go TrackAll(sys.io, orders, depots.Items(), &arrivals)
        for _ in 0..orders.Len() {
            arrival := arrivals.Recv(sys.io) else { break }
            minutes += arrival.minutes
            longest = math.Max(longest, arrival.minutes)
            if arrival.delivered { delivered += 1 }
            hours[arrival.minutes / 60] += 1
        }
    }
    var spread := 0
    for n in hours {
        spread = Mix(spread, n)
    }
    var check := 0
    for d in &depots {
        g := try d.Lock(sys.io)
        check = Mix(check, g.Ref().parcels * 1000003 + g.Ref().minutes)
        g.Unlock()
    }
    try sys.Print("track {minutes} {longest} {delivered} {spread} {check}\n")
}

// ---------------------------------------------------------------- report

struct Member {
    key: str
    item: Json
}

enum Json {
    Flag(on: bool)
    Number(n: int)
    Text(s: str)
    Array(items: []Json)
    Object(members: []Member)
}

WriteText(s: str, out: mut Text): OutOfMemory!void {
    try out.PushChar('"')
    var start := 0
    for i in 0..s.Len() {
        c := s.Byte(i)
        if c == b'"' || c == b'\\' {
            try out.Push(s[start..i])
            try out.PushChar('\\')
            start = i
        }
    }
    try out.Push(s[start..])
    try out.PushChar('"')
}

WriteJson(v: &Json, out: mut Text): OutOfMemory|WriteError!void {
    match *v {
        .Flag(on) { try out.Push(if on { "true" } else { "false" }) }
        .Number(n) {
            var w := out.Writer()
            try Print(mut w, "{n}")
        }
        .Text(s) { try WriteText(s, out) }
        .Array(items) {
            try out.PushChar('[')
            for i in 0..items.Len() {
                if i > 0 { try out.PushChar(',') }
                try WriteJson(&items[i], out)
            }
            try out.PushChar(']')
        }
        .Object(members) {
            try out.PushChar('{')
            for i in 0..members.Len() {
                if i > 0 { try out.PushChar(',') }
                try WriteText(members[i].key, out)
                try out.PushChar(':')
                try WriteJson(&members[i].item, out)
            }
            try out.PushChar('}')
        }
    }
}

error NotJson(at: int)

struct JsonReader {
    text: str
    at: int
}

JsonReader.Peek(&self): u8 {
    return if self.at < self.text.Len() { self.text.Byte(self.at) } else { 0 }
}

JsonReader.Expect(mut self, c: u8): NotJson!void {
    if self.Peek() != c { fail NotJson(at: self.at) }
    self.at += 1
}

JsonReader.Str(mut self, a: &Arena): NotJson|OutOfMemory!str from a, self.text {
    try self.Expect(b'"')
    text := self.text
    var start := self.at
    // A text without a backslash is a piece of the whole.
    for self.Peek() != b'"' && self.Peek() != b'\\' {
        if self.at >= text.Len() { fail NotJson(at: self.at) }
        self.at += 1
    }
    if text.Byte(self.at) == b'"' {
        self.at += 1
        return text[start..self.at - 1]
    }
    var out := Text.New(a)
    for {
        if self.at >= text.Len() { fail NotJson(at: self.at) }
        c := text.Byte(self.at)
        if c == b'"' { break }
        if c == b'\\' {
            try out.Push(text[start..self.at])
            self.at += 1
            start = self.at
        }
        self.at += 1
    }
    try out.Push(text[start..self.at])
    self.at += 1
    return out.Done()
}

JsonReader.Word(mut self, w: str, on: bool): NotJson!Json {
    if !self.text[self.at..].StartsWith(w) { fail NotJson(at: self.at) }
    self.at += w.Len()
    return Json.Flag(on)
}

JsonReader.Value(mut self, a: &Arena): NotJson|OutOfMemory!Json from a, self.text *self into a {
    match self.Peek() {
        b'{' {
            var members := List[Member].New(a)
            for {
                self.at += 1
                key := try self.Str(a)
                try self.Expect(b':')
                item := try self.Value(a)
                try members.Push(Member(key, item))
                if self.Peek() != b',' { break }
            }
            try self.Expect(b'}')
            return Json.Object(members: members.Done()[..])
        }
        b'[' {
            var items := List[Json].New(a)
            self.at += 1
            if self.Peek() != b']' {
                for {
                    try items.Push(try self.Value(a))
                    if self.Peek() != b',' { break }
                    self.at += 1
                }
            }
            try self.Expect(b']')
            return Json.Array(items: items.Done()[..])
        }
        b'"' { return Json.Text(s: try self.Str(a)) }
        b't' { return try self.Word("true", true) }
        b'f' { return try self.Word("false", false) }
        _ {}
    }
    start := self.at
    var n := 0
    for self.Peek() >= b'0' && self.Peek() <= b'9' {
        n = n * 10 + int(self.Peek() - b'0')
        self.at += 1
    }
    if self.at == start { fail NotJson(at: start) }
    return Json.Number(n)
}

struct Totals {
    values: int
    numbers: int
    texts: int
    flags: int
}

Totals.Count(mut self, v: &Json) {
    self.values += 1
    match *v {
        .Flag(on) {
            if on { self.flags += 1 }
        }
        .Number(n) { self.numbers += n }
        .Text(s) { self.texts += s.Len() }
        .Array(items) {
            for i in 0..items.Len() {
                self.Count(&items[i])
            }
        }
        .Object(members) {
            for i in 0..members.Len() {
                self.Count(&members[i].item)
            }
        }
    }
}

ReportOrders(sys: &System, a: &Arena, orders: []Order, ranked: []Ranked): OutOfMemory|WriteError|NotJson|fs.Error!void {
    var zones := List[Json].New(a)
    var parcels := List[Json].New(a)
    var cents := 0
    for i in 0..ranked.Len() {
        r := &ranked[i]
        o := &orders[r.at]
        cents += r.cents
        if parcels.Len() < Listed {
            var members := try List[Member].WithCapacity(a, 5)
            try {
                members.Push(Member(key: "id", item: Json.Number(n: o.id)))
                members.Push(Member(key: "customer", item: Json.Text(s: o.customer)))
                members.Push(Member(key: "cents", item: Json.Number(n: r.cents)))
                members.Push(Member(key: "heavy", item: Json.Flag(on: o.grams > 20000)))
                members.Push(Member(key: "note", item: Json.Text(s: o.note)))
                parcels.Push(Json.Object(members: members.Done()[..]))
            }
        }
        if i + 1 == ranked.Len() || ranked[i + 1].zone != r.zone {
            var members := List[Member].New(a)
            try {
                members.Push(Member(key: "zone", item: Json.Number(n: r.zone)))
                members.Push(Member(key: "cents", item: Json.Number(n: cents)))
                members.Push(Member(key: "parcels", item: Json.Array(items: Replace(mut parcels, List[Json].New(a)).Done()[..])))
                zones.Push(Json.Object(members: members.Done()[..]))
            }
            cents = 0
        }
    }
    var out := Text.New(a)
    whole := Json.Array(items: zones.Done()[..])
    try WriteJson(&whole, mut out)
    try fs.WriteAll(sys.io, ReportFile, out.Str().AsBytes())
    text := try fs.ReadText(a, sys.io, ReportFile)
    try fs.Remove(sys.io, ReportFile)
    var r := JsonReader(text, at: 0)
    v := try r.Value(a)
    var t := Totals(values: 0, numbers: 0, texts: 0, flags: 0)
    t.Count(&v)
    try sys.Print("report {n} {values} {numbers} {texts} {flags}\n", (
        n: text.Len(), values: t.values, numbers: t.numbers, texts: t.texts, flags: t.flags,
    ))
}

// ----------------------------------------------------------------

Lap(sys: &System, step: str, last: mut time.Instant): WriteError!void {
    now := time.Now(sys.io)
    try sys.PrintErr("{step} {micros}\n", (step, micros: now.Since(*last).Nanos() / 1000))
    *last = now
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError|Canceled|NotJson|fs.Error!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var last := time.Now(sys.io)
    text := try WriteOrders(a, size)
    try sys.Print("write {n}\n", (n: text.Len()))
    try Lap(sys, "write", mut last)
    orders := try ParseOrders(sys, a, text, size)
    try Lap(sys, "parse", mut last)
    accounts := try GroupOrders(sys, a, mut *orders)
    try Lap(sys, "group", mut last)
    prices := try PriceOrders(sys, a, orders[..], accounts[..])
    try Lap(sys, "price", mut last)
    ranked := try SortOrders(sys, a, orders[..], prices[..], accounts[..])
    try Lap(sys, "sort", mut last)
    try IndexOrders(sys, orders[..], size)
    try Lap(sys, "index", mut last)
    try RouteOrders(sys, a, orders[..], ranked[..])
    try Lap(sys, "route", mut last)
    try TrackOrders(sys, a, orders[..])
    try Lap(sys, "track", mut last)
    try ReportOrders(sys, a, orders[..], ranked[..])
    try Lap(sys, "report", mut last)
}
