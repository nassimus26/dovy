// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in Rust: the nine steps of main.dovy. The orders borrow from the
// text, the rules are trait objects, the promotions boxed closures, and
// every parcel is a tokio task, since Rust's standard library has no light
// tasks. The maps hash with rustc-hash, as fast Rust programs do.

use rustc_hash::{FxHashMap, FxHashSet};
use std::borrow::Cow;
use std::fmt::Write as _;
use std::hash::Hash;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const ZONES: usize = 64;
const TARIFFS: i64 = 8;
const TOUR: usize = 100;
const THREADS: usize = 4;
const DEPOTS: usize = 16;
const LISTED: usize = 1000;
const MOD: i64 = 1000000007;
const REPORT: &str = "parcels.json";

const WORDS: [&str; 32] = [
    "amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
    "inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
    "quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
    "yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
];
const SERVICES: [&str; 4] = ["standard", "express", "night", "bulk"];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Service {
    Standard,
    Express,
    Night,
    Bulk,
}

// Numbers from a Lehmer generator, the same in every language.
struct Dice(u64);

impl Dice {
    fn next(&mut self, n: u64) -> i64 {
        self.0 = self.0 * 48271 % 2147483647;
        (self.0 % n) as i64
    }
}

fn mix(check: i64, n: i64) -> i64 {
    ((check * 31 + n) as u64 % MOD as u64) as i64
}

// ---------------------------------------------------------------- write

fn push_int(out: &mut Vec<u8>, mut v: i64) {
    let mut d = [0u8; 20];
    let mut k = 20;
    loop {
        k -= 1;
        d[k] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&d[k..]);
}

fn write_orders(size: i64) -> String {
    let customers = size as u64 / 256 + 1;
    let mut out: Vec<u8> = Vec::with_capacity(size as usize * 72 + 64);
    let mut dice = Dice(1);
    for id in 0..size {
        let family = WORDS[dice.next(32) as usize];
        let number = dice.next(customers);
        let zone = dice.next(ZONES as u64);
        let grams = 100 + dice.next(29900);
        let service = SERVICES[dice.next(4) as usize];
        let x = dice.next(10000);
        let y = dice.next(10000);
        let first = WORDS[dice.next(32) as usize];
        let second = WORDS[dice.next(32) as usize];
        let bx = dice.next(1000);
        let quoted = dice.next(8) == 0;
        let damage = dice.next(40);
        push_int(&mut out, id);
        out.push(b';');
        out.extend_from_slice(family.as_bytes());
        out.push(b'-');
        push_int(&mut out, number);
        out.push(b';');
        push_int(&mut out, if damage == 3 { zone + ZONES as i64 } else { zone });
        out.push(b';');
        push_int(&mut out, grams / 1000);
        let digit = |n: i64| b'0' + (n % 10) as u8;
        out.extend_from_slice(&[if damage == 1 { b'x' } else { b'.' }, digit(grams / 100), digit(grams / 10), digit(grams), b';']);
        out.extend_from_slice(if damage == 2 { "rocket" } else { service }.as_bytes());
        if damage != 0 {
            out.push(b';');
            push_int(&mut out, x);
            out.push(b';');
            push_int(&mut out, y);
            out.push(b';');
            let parts = if quoted { ["\"", " \"\"", "\"\"; box"] } else { ["", " ", " box"] };
            for (part, word) in parts.iter().zip([first, second, ""]) {
                out.extend_from_slice(part.as_bytes());
                out.extend_from_slice(word.as_bytes());
            }
            push_int(&mut out, bx);
            if quoted {
                out.push(b'"');
            }
        }
        out.push(b'\n');
    }
    String::from_utf8(out).expect("the text is ASCII")
}

// ---------------------------------------------------------------- parse

struct Order<'a> {
    id: i64,
    customer: &'a str,
    zone: usize,
    grams: i64,
    service: Service,
    x: i64,
    y: i64,
    note: Cow<'a, str>,
    account: usize,
}

enum Damage {
    Missing,
    BadNumber,
    BadService,
    BadZone,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn field(&mut self) -> Result<&'a str, Damage> {
        let start = self.at;
        let rest = &self.text.as_bytes()[start..];
        let n = rest.iter().position(|&c| c == b';' || c == b'\n').unwrap_or(rest.len());
        self.at = start + n;
        if n == 0 {
            return Err(Damage::Missing);
        }
        if rest[n] == b';' {
            self.at += 1;
        }
        Ok(&self.text[start..start + n])
    }

    fn number(&mut self, end: u8) -> Result<i64, Damage> {
        let bytes = self.text.as_bytes();
        let (mut i, mut n) = (self.at, 0);
        while bytes[i].is_ascii_digit() {
            n = n * 10 + (bytes[i] - b'0') as i64;
            i += 1;
        }
        if i == self.at {
            return Err(if bytes[i] == b'\n' { Damage::Missing } else { Damage::BadNumber });
        }
        self.at = i;
        if bytes[i] != end {
            return Err(Damage::BadNumber);
        }
        self.at = i + 1;
        Ok(n)
    }

    // Kilograms with three decimals, in grams.
    fn weight(&mut self) -> Result<i64, Damage> {
        Ok(self.number(b'.')? * 1000 + self.number(b';')?)
    }

    fn service(&mut self) -> Result<Service, Damage> {
        match self.field()? {
            "standard" => Ok(Service::Standard),
            "express" => Ok(Service::Express),
            "night" => Ok(Service::Night),
            "bulk" => Ok(Service::Bulk),
            _ => Err(Damage::BadService),
        }
    }

    // The last field: the rest of the line, or a quoted text.
    fn note(&mut self) -> Cow<'a, str> {
        let rest = &self.text[self.at..];
        if !rest.starts_with('"') {
            let n = rest.bytes().position(|c| c == b'\n').unwrap_or(rest.len());
            self.at += n;
            return Cow::Borrowed(&rest[..n]);
        }
        let mut out = String::with_capacity(32);
        self.at += 1;
        loop {
            let rest = &self.text[self.at..];
            let n = rest.bytes().position(|c| c == b'"').unwrap_or(rest.len());
            out.push_str(&rest[..n]);
            self.at += n + 1;
            if self.text.as_bytes()[self.at] != b'"' {
                return Cow::Owned(out);
            }
            out.push('"');
            self.at += 1;
        }
    }

    fn order(&mut self) -> Result<Order<'a>, Damage> {
        let id = self.number(b';')?;
        let customer = self.field()?;
        let zone = self.number(b';')? as usize;
        if zone >= ZONES {
            return Err(Damage::BadZone);
        }
        let grams = self.weight()?;
        let service = self.service()?;
        let x = self.number(b';')?;
        let y = self.number(b';')?;
        Ok(Order { id, customer, zone, grams, service, x, y, note: self.note(), account: 0 })
    }
}

fn parse_orders(text: &str, size: i64) -> Vec<Order<'_>> {
    let mut orders = Vec::with_capacity(size as usize);
    let (mut missing, mut numbers, mut services, mut zones, mut grams, mut noted) = (0, 0, 0, 0, 0, 0);
    let mut r = Reader { text, at: 0 };
    while r.at < text.len() {
        match r.order() {
            Ok(o) => {
                grams += o.grams;
                noted += o.note.len();
                orders.push(o);
            }
            Err(Damage::Missing) => missing += 1,
            Err(Damage::BadNumber) => numbers += 1,
            Err(Damage::BadService) => services += 1,
            Err(Damage::BadZone) => zones += 1,
        }
        let rest = &text.as_bytes()[r.at..];
        r.at += rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len()) + 1;
    }
    println!("parse {} {missing} {numbers} {services} {zones} {grams} {noted}", orders.len());
    orders
}

// ---------------------------------------------------------------- group

struct Account<'a> {
    name: &'a str,
    index: usize,
    orders: i64,
    grams: i64,
    zones: u64,
}

#[derive(PartialEq, Eq, Hash)]
struct Lane {
    zone: usize,
    service: Service,
}

// Sums `amount` of every element under its `key`.
fn tally<T, K: Hash + Eq>(items: &[T], key: impl Fn(&T) -> K, amount: impl Fn(&T) -> i64) -> FxHashMap<K, i64> {
    let mut sums = FxHashMap::default();
    for item in items {
        *sums.entry(key(item)).or_insert(0) += amount(item);
    }
    sums
}

fn group_orders<'a>(orders: &mut [Order<'a>]) -> Vec<Account<'a>> {
    let mut accounts: Vec<Account<'a>> = Vec::new();
    let mut by_name: FxHashMap<&str, usize> = FxHashMap::default();
    for o in orders.iter_mut() {
        let index = *by_name.entry(o.customer).or_insert_with(|| {
            accounts.push(Account { name: o.customer, index: accounts.len(), orders: 0, grams: 0, zones: 0 });
            accounts.len() - 1
        });
        let a = &mut accounts[index];
        a.orders += 1;
        a.grams += o.grams;
        a.zones |= 1 << o.zone;
        o.account = index;
    }
    let visited: u32 = accounts.iter().map(|a| a.zones.count_ones()).sum();

    let zones = tally(orders, |o| o.zone, |o| o.grams);
    let of = |z: usize| zones.get(&z).copied().unwrap_or(0);
    let top = (0..ZONES).fold(0, |top, z| if of(z) > of(top) { z } else { top });
    let lanes = tally(orders, |o| Lane { zone: o.zone, service: o.service }, |_| 1);
    let busiest = lanes.values().copied().max().unwrap_or(0);

    let mut words: FxHashMap<&str, i64> = FxHashMap::default();
    let mut cells: FxHashSet<i64> = FxHashSet::default();
    for o in orders.iter() {
        for w in o.note.split(' ') {
            *words.entry(w).or_insert(0) += 1;
        }
        cells.insert(o.x / 50 * 200 + o.y / 50);
    }
    let (mut word, mut uses) = ("", 0);
    for (&w, &n) in &words {
        if n > uses || (n == uses && w < word) {
            (word, uses) = (w, n);
        }
    }
    println!(
        "group {} {visited} {top} {} {} {busiest} {} {word} {uses} {}",
        accounts.len(), of(top), lanes.len(), words.len(), cells.len()
    );
    accounts
}

// ---------------------------------------------------------------- price

// What a rule makes of a price in cents.
trait Rule {
    fn apply(&self, o: &Order, cents: i64) -> i64;
}

struct Base {
    prices: [i64; 4],
}
struct Weight {
    free: i64,
    per_kilo: i64,
}
struct Distance {
    x: i64,
    y: i64,
    per100: i64,
}
struct Surcharge {
    zones: [i64; ZONES],
}
struct Loyalty<'a> {
    accounts: &'a [Account<'a>],
    from: i64,
    percent: i64,
}

impl Rule for Base {
    fn apply(&self, o: &Order, cents: i64) -> i64 {
        cents + self.prices[o.service as usize]
    }
}
impl Rule for Weight {
    fn apply(&self, o: &Order, cents: i64) -> i64 {
        if o.grams > self.free { cents + (o.grams - self.free) * self.per_kilo / 1000 } else { cents }
    }
}
impl Rule for Distance {
    fn apply(&self, o: &Order, cents: i64) -> i64 {
        cents + ((o.x - self.x).abs() + (o.y - self.y).abs()) * self.per100 / 100
    }
}
impl Rule for Surcharge {
    fn apply(&self, o: &Order, cents: i64) -> i64 {
        cents + self.zones[o.zone]
    }
}
impl Rule for Loyalty<'_> {
    fn apply(&self, o: &Order, cents: i64) -> i64 {
        if self.accounts[o.account].orders >= self.from { cents - cents * self.percent / 100 } else { cents }
    }
}

type Promotion = Box<dyn Fn(&Order, i64) -> i64>;

fn every_nth(n: i64, percent: i64) -> Promotion {
    Box::new(move |o, cents| if o.id % n == 0 { cents - cents * percent / 100 } else { cents })
}

fn heavy(from: i64, percent: i64) -> Promotion {
    Box::new(move |o, cents| if o.grams > from { cents - cents * percent / 100 } else { cents })
}

fn round_up(step: i64) -> Promotion {
    Box::new(move |_, cents| (cents + step - 1) / step * step)
}

// One promotion that does what `first` does, then `second`.
fn chain(first: Promotion, second: Promotion) -> Promotion {
    Box::new(move |o, cents| second(o, first(o, cents)))
}

fn price_orders(orders: &[Order], accounts: &[Account]) -> Vec<i64> {
    let mut best = vec![1i64 << 40; orders.len()];
    let mut check = 0;
    for t in 0..TARIFFS {
        let zones = std::array::from_fn(|z| (z as i64 * 37 + t * 11) % 90);
        let mut rules: Vec<Box<dyn Rule>> = vec![
            Box::new(Base { prices: [400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t] }),
            Box::new(Weight { free: 1000 + 500 * t, per_kilo: 80 + 5 * t }),
            Box::new(Distance { x: 1400 * t, y: 10000 - 1400 * t, per100: 12 + t }),
            Box::new(Surcharge { zones }),
        ];
        if t % 2 == 1 {
            rules.push(Box::new(Loyalty { accounts, from: 4 + t, percent: 3 + t }));
        }
        let promotion = chain(chain(every_nth(7 + t, 10), heavy(20000 - 500 * t, 5)), round_up(5));
        let mut sum = 0;
        for (o, best) in orders.iter().zip(&mut best) {
            let cents = rules.iter().fold(0, |cents, rule| rule.apply(o, cents));
            let cents = promotion(o, cents);
            sum += cents;
            *best = cents.min(*best);
        }
        check = mix(check, sum);
    }
    println!("price {} {check}", best.iter().sum::<i64>());
    best
}

// ---------------------------------------------------------------- sort

#[derive(Clone, Copy)]
struct Ranked {
    zone: usize,
    cents: i64,
    id: i64,
    at: usize,
}

#[derive(Clone, Copy)]
struct Load {
    grams: i64,
    id: i64,
}

// A binary heap whose first element is the one `before` puts first.
struct Heap<T, F> {
    items: Vec<T>,
    before: F,
}

impl<T: Copy, F: Fn(&T, &T) -> bool> Heap<T, F> {
    fn push(&mut self, item: T) {
        let mut i = self.items.len();
        self.items.push(item);
        while i > 0 && (self.before)(&item, &self.items[(i - 1) / 2]) {
            self.items[i] = self.items[(i - 1) / 2];
            i = (i - 1) / 2;
        }
        self.items[i] = item;
    }

    fn pop(&mut self) -> Option<T> {
        let last = self.items.pop()?;
        let n = self.items.len();
        if n == 0 {
            return Some(last);
        }
        let first = self.items[0];
        let mut i = 0;
        loop {
            let mut child = 2 * i + 1;
            if child >= n {
                break;
            }
            if child + 1 < n && (self.before)(&self.items[child + 1], &self.items[child]) {
                child += 1;
            }
            if !(self.before)(&self.items[child], &last) {
                break;
            }
            self.items[i] = self.items[child];
            i = child;
        }
        self.items[i] = last;
        Some(first)
    }
}

// The `k` elements that `before` puts last, the first of them first.
fn largest<T: Copy>(items: impl Iterator<Item = T>, k: usize, before: impl Fn(&T, &T) -> bool) -> Vec<T> {
    let mut heap = Heap { items: Vec::with_capacity(k), before };
    for item in items {
        if heap.items.len() < k {
            heap.push(item);
        } else if (heap.before)(&heap.items[0], &item) {
            heap.pop();
            heap.push(item);
        }
    }
    std::iter::from_fn(|| heap.pop()).collect()
}

fn sort_orders(orders: &[Order], prices: &[i64], accounts: &[Account]) -> Vec<Ranked> {
    let mut ranked: Vec<Ranked> =
        orders.iter().zip(prices).enumerate().map(|(at, (o, &cents))| Ranked { zone: o.zone, cents, id: o.id, at }).collect();
    ranked.sort_unstable_by(|a, b| a.zone.cmp(&b.zone).then(b.cents.cmp(&a.cents)).then(a.id.cmp(&b.id)));
    let check = ranked.iter().fold(0, |c, r| mix(c, r.id));
    let mut by_name: Vec<&Account> = accounts.iter().collect();
    by_name.sort_unstable_by(|a, b| a.name.cmp(b.name));
    let names = by_name.iter().fold(0, |c, a| mix(c, a.index as i64));
    let loads = orders.iter().map(|o| Load { grams: o.grams, id: o.id });
    let heaviest = largest(loads, 1000, |a, b| a.grams < b.grams || (a.grams == b.grams && a.id < b.id)).iter().fold(0, |c, l| mix(c, l.id));
    let loyal = largest(accounts.iter(), 1000, |a, b| a.grams < b.grams || (a.grams == b.grams && a.index < b.index))
        .iter()
        .fold(0, |c, a| mix(c, a.index as i64));
    println!("sort {check} {names} {heaviest} {loyal}");
    ranked
}

// ---------------------------------------------------------------- index

struct Node {
    key: i64,
    at: usize,
    left: Option<Box<Node>>,
    right: Option<Box<Node>>,
}

fn insert(root: &mut Option<Box<Node>>, key: i64, at: usize) -> i64 {
    let (mut link, mut depth) = (root, 1);
    while let Some(n) = link {
        link = if key < n.key { &mut n.left } else { &mut n.right };
        depth += 1;
    }
    *link = Some(Box::new(Node { key, at, left: None, right: None }));
    depth
}

fn find(root: &Option<Box<Node>>, key: i64) -> Option<usize> {
    let mut link = root;
    while let Some(n) = link {
        if n.key == key {
            return Some(n.at);
        }
        link = if key < n.key { &n.left } else { &n.right };
    }
    None
}

fn remove(root: &mut Option<Box<Node>>, key: i64) -> bool {
    let mut link = root;
    while link.as_ref().is_some_and(|n| n.key != key) {
        let n = link.as_mut().unwrap();
        link = if key < n.key { &mut n.left } else { &mut n.right };
    }
    let Some(n) = link else { return false };
    if n.left.is_none() {
        *link = n.right.take();
    } else if n.right.is_none() {
        *link = n.left.take();
    } else {
        // The smallest of the right side takes this node's place.
        let mut least = &mut n.right;
        while least.as_ref().unwrap().left.is_some() {
            least = &mut least.as_mut().unwrap().left;
        }
        let taken = least.take().unwrap();
        (n.key, n.at) = (taken.key, taken.at);
        *least = taken.right;
    }
    true
}

fn walk(node: &Option<Box<Node>>, check: i64) -> i64 {
    match node {
        Some(n) => walk(&n.right, mix(walk(&n.left, check), n.at as i64)),
        None => check,
    }
}

fn key_of(id: i64) -> i64 {
    id * 2654435761 % 4294967296
}

fn index_orders(orders: &[Order], size: i64) {
    let mut root = None;
    let depth = orders.iter().enumerate().fold(0, |d, (i, o)| insert(&mut root, key_of(o.id), i).max(d));
    let (mut found, mut sum) = (0, 0);
    for q in 0..2 * size {
        if let Some(at) = find(&root, key_of(q)) {
            found += 1;
            sum += at;
        }
    }
    let removed = (0..size).step_by(2).filter(|&q| remove(&mut root, key_of(q))).count();
    println!("index {depth} {found} {sum} {removed} {}", walk(&root, 0));
}

// ---------------------------------------------------------------- route

#[derive(Clone, Copy)]
struct Stop {
    x: i64,
    y: i64,
    id: i64,
}

#[derive(Clone, Copy, Default)]
struct Tour {
    millis: i64,
    check: i64,
}

const HUB: Stop = Stop { x: 5000, y: 5000, id: 0 };

fn between(a: Stop, b: Stop) -> f64 {
    let (dx, dy) = (a.x - b.x, a.y - b.y);
    ((dx * dx + dy * dy) as f64).sqrt()
}

// The stops from the hub and back: each time the nearest one next, then
// pairs of legs crossed over while that makes the tour shorter.
fn plan(stops: &mut [Stop]) -> Tour {
    let n = stops.len();
    let mut from = HUB;
    for i in 0..n {
        let (mut best, mut least) = (i, i64::MAX);
        for (j, s) in stops.iter().enumerate().skip(i) {
            let (dx, dy) = (s.x - from.x, s.y - from.y);
            let d = dx * dx + dy * dy;
            if d < least {
                (best, least) = (j, d);
            }
        }
        stops.swap(i, best);
        from = stops[i];
    }
    let (mut better, mut pass) = (true, 0);
    while better && pass < 4 {
        better = false;
        pass += 1;
        for i in 0..n - 1 {
            let a = if i == 0 { HUB } else { stops[i - 1] };
            let mut b = stops[i];
            let mut ab = between(a, b);
            for j in i + 1..n {
                let c = stops[j];
                let d = if j + 1 == n { HUB } else { stops[j + 1] };
                if between(a, c) + between(b, d) < ab + between(c, d) - 0.0000001 {
                    stops[i..=j].reverse();
                    b = c;
                    ab = between(a, b);
                    better = true;
                }
            }
        }
    }
    let (mut length, mut check) = (0.0, 0);
    from = HUB;
    for &s in stops.iter() {
        length += between(from, s);
        check = mix(check, s.id);
        from = s;
    }
    length += between(from, HUB);
    Tour { millis: (length * 1000.0).floor() as i64, check }
}

fn route_orders(orders: &[Order], ranked: &[Ranked]) {
    let mut tours: Vec<Vec<Stop>> = Vec::new();
    for zone in ranked.chunk_by(|a, b| a.zone == b.zone) {
        for part in zone.chunks(TOUR) {
            tours.push(part.iter().map(|r| &orders[r.at]).map(|o| Stop { x: o.x, y: o.y, id: o.id }).collect());
        }
    }
    let next = AtomicUsize::new(0);
    let mut plans = vec![Tour::default(); tours.len()];
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(stops) = tours.get(i) else { return done };
                        done.push((i, plan(&mut stops.clone())));
                    }
                })
            })
            .collect();
        for w in workers {
            for (i, tour) in w.join().unwrap() {
                plans[i] = tour;
            }
        }
    });
    let millis: i64 = plans.iter().map(|p| p.millis).sum();
    println!("route {} {millis} {}", plans.len(), plans.iter().fold(0, |c, p| mix(c, p.check)));
}

// ---------------------------------------------------------------- track

#[derive(Clone, Copy, PartialEq)]
enum State {
    Booked,
    Loaded,
    Moving,
    Held,
    Delivered,
}

struct Arrival {
    minutes: i64,
    delivered: bool,
}

#[derive(Default)]
struct Depot {
    parcels: i64,
    minutes: i64,
}

// What happens to a parcel in at most 24 scans.
fn journey(id: i64) -> Arrival {
    let (mut dice, mut state, mut minutes) = (Dice(id as u64 + 1), State::Booked, 0);
    for _ in 0..24 {
        let roll = dice.next(240);
        let event = roll % 4;
        minutes += roll / 4;
        state = match (state, event) {
            (State::Booked, 0) => State::Booked,
            (State::Booked, _) => State::Loaded,
            (State::Loaded, 1) | (State::Moving, 3) => State::Held,
            (State::Moving, 2) | (State::Delivered, _) => State::Delivered,
            (State::Loaded | State::Moving, _) => State::Moving,
            (State::Held, _) => {
                minutes += 30;
                State::Moving
            }
        };
        if state == State::Delivered {
            break;
        }
    }
    Arrival { minutes, delivered: state == State::Delivered }
}

fn track_orders(orders: &[Order]) {
    static STATIONS: [Mutex<Depot>; DEPOTS] = [const { Mutex::new(Depot { parcels: 0, minutes: 0 }) }; DEPOTS];
    let parcels: Vec<(i64, usize)> = orders.iter().map(|o| (o.id, o.zone % DEPOTS)).collect();
    let count = parcels.len();
    let runtime = tokio::runtime::Builder::new_multi_thread().build().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Arrival>(1024);
    runtime.spawn(async move {
        for (id, depot) in parcels {
            let tx = tx.clone();
            tokio::spawn(async move {
                let a = journey(id);
                {
                    let mut d = STATIONS[depot].lock().unwrap();
                    d.parcels += 1;
                    d.minutes += a.minutes;
                }
                let _ = tx.send(a).await;
            });
        }
    });
    let (mut minutes, mut longest, mut delivered, mut hours) = (0, 0, 0, [0; 64]);
    runtime.block_on(async {
        for _ in 0..count {
            let Some(a) = rx.recv().await else { break };
            minutes += a.minutes;
            longest = a.minutes.max(longest);
            delivered += a.delivered as i64;
            hours[(a.minutes / 60) as usize] += 1;
        }
    });
    let spread = hours.iter().fold(0, |c, &n| mix(c, n));
    let check = STATIONS.iter().map(|d| d.lock().unwrap()).fold(0, |c, d| mix(c, d.parcels * 1000003 + d.minutes));
    println!("track {minutes} {longest} {delivered} {spread} {check}");
}

// ---------------------------------------------------------------- report

enum Json<'a> {
    Flag(bool),
    Number(i64),
    Text(Cow<'a, str>),
    Array(Vec<Json<'a>>),
    Object(Vec<(Cow<'a, str>, Json<'a>)>),
}

fn write_text(s: &str, out: &mut String) {
    out.push('"');
    let mut start = 0;
    for (i, c) in s.bytes().enumerate() {
        if c == b'"' || c == b'\\' {
            out.push_str(&s[start..i]);
            out.push('\\');
            start = i;
        }
    }
    out.push_str(&s[start..]);
    out.push('"');
}

fn write_json(v: &Json, out: &mut String) {
    match v {
        Json::Flag(on) => out.push_str(if *on { "true" } else { "false" }),
        Json::Number(n) => write!(out, "{n}").unwrap(),
        Json::Text(s) => write_text(s, out),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Json::Object(fields) => {
            out.push('{');
            for (i, (key, item)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_text(key, out);
                out.push(':');
                write_json(item, out);
            }
            out.push('}');
        }
    }
}

#[derive(Debug)]
struct BadJson(#[allow(dead_code)] usize);

struct JsonReader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> JsonReader<'a> {
    fn peek(&self) -> u8 {
        self.text.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    fn expect(&mut self, c: u8) -> Result<(), BadJson> {
        if self.peek() != c {
            return Err(BadJson(self.at));
        }
        self.at += 1;
        Ok(())
    }

    fn string(&mut self) -> Result<Cow<'a, str>, BadJson> {
        self.expect(b'"')?;
        let mut start = self.at;
        let mut out = String::new();
        loop {
            let rest = &self.text.as_bytes()[self.at..];
            self.at += rest.iter().position(|&c| c == b'"' || c == b'\\').ok_or(BadJson(self.at))?;
            let part = &self.text[start..self.at];
            if self.peek() == b'"' {
                self.at += 1;
                if out.is_empty() {
                    return Ok(Cow::Borrowed(part));
                }
                out.push_str(part);
                return Ok(Cow::Owned(out));
            }
            out.push_str(part);
            start = self.at + 1;
            self.at += 2;
        }
    }

    fn word(&mut self, w: &str, v: Json<'a>) -> Result<Json<'a>, BadJson> {
        if !self.text[self.at..].starts_with(w) {
            return Err(BadJson(self.at));
        }
        self.at += w.len();
        Ok(v)
    }

    fn value(&mut self) -> Result<Json<'a>, BadJson> {
        match self.peek() {
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                loop {
                    let key = self.string()?;
                    self.expect(b':')?;
                    fields.push((key, self.value()?));
                    if self.peek() != b',' {
                        break;
                    }
                    self.at += 1;
                }
                self.expect(b'}')?;
                Ok(Json::Object(fields))
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                if self.peek() != b']' {
                    items.push(self.value()?);
                    while self.peek() == b',' {
                        self.at += 1;
                        items.push(self.value()?);
                    }
                }
                self.expect(b']')?;
                Ok(Json::Array(items))
            }
            b'"' => Ok(Json::Text(self.string()?)),
            b't' => self.word("true", Json::Flag(true)),
            b'f' => self.word("false", Json::Flag(false)),
            _ => {
                let start = self.at;
                let mut n = 0;
                while self.peek().is_ascii_digit() {
                    n = n * 10 + (self.peek() - b'0') as i64;
                    self.at += 1;
                }
                if self.at > start { Ok(Json::Number(n)) } else { Err(BadJson(start)) }
            }
        }
    }
}

#[derive(Default)]
struct Totals {
    values: i64,
    numbers: i64,
    texts: usize,
    flags: i64,
}

fn count(v: &Json, t: &mut Totals) {
    t.values += 1;
    match v {
        Json::Flag(on) => t.flags += *on as i64,
        Json::Number(n) => t.numbers += n,
        Json::Text(s) => t.texts += s.len(),
        Json::Array(items) => items.iter().for_each(|item| count(item, t)),
        Json::Object(fields) => fields.iter().for_each(|(_, item)| count(item, t)),
    }
}

fn report_orders(orders: &[Order], ranked: &[Ranked]) -> std::io::Result<()> {
    let mut zones = Vec::new();
    for zone in ranked.chunk_by(|a, b| a.zone == b.zone) {
        let parcels = zone
            .iter()
            .take(LISTED)
            .map(|r| {
                let o = &orders[r.at];
                Json::Object(vec![
                    ("id".into(), Json::Number(o.id)),
                    ("customer".into(), Json::Text(o.customer.into())),
                    ("cents".into(), Json::Number(r.cents)),
                    ("heavy".into(), Json::Flag(o.grams > 20000)),
                    ("note".into(), Json::Text(Cow::Borrowed(&o.note))),
                ])
            })
            .collect();
        zones.push(Json::Object(vec![
            ("zone".into(), Json::Number(zone[0].zone as i64)),
            ("cents".into(), Json::Number(zone.iter().map(|r| r.cents).sum())),
            ("parcels".into(), Json::Array(parcels)),
        ]));
    }
    let mut out = String::new();
    write_json(&Json::Array(zones), &mut out);
    std::fs::write(REPORT, out)?;
    let text = std::fs::read_to_string(REPORT)?;
    std::fs::remove_file(REPORT)?;
    let tree = JsonReader { text: &text, at: 0 }.value().map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    let mut t = Totals::default();
    count(&tree, &mut t);
    println!("report {} {} {} {} {}", text.len(), t.values, t.numbers, t.texts, t.flags);
    Ok(())
}

// ----------------------------------------------------------------

fn main() -> std::io::Result<()> {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut last = Instant::now();
    let mut lap = |step: &str| {
        let now = Instant::now();
        eprintln!("{step} {}", (now - last).as_micros());
        last = now;
    };
    let text = write_orders(size);
    println!("write {}", text.len());
    lap("write");
    let mut orders = parse_orders(&text, size);
    lap("parse");
    let accounts = group_orders(&mut orders);
    lap("group");
    let prices = price_orders(&orders, &accounts);
    lap("price");
    let ranked = sort_orders(&orders, &prices, &accounts);
    lap("sort");
    index_orders(&orders, size);
    lap("index");
    route_orders(&orders, &ranked);
    lap("route");
    track_orders(&orders);
    lap("track");
    report_orders(&orders, &ranked)?;
    lap("report");
    Ok(())
}
