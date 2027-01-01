// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A crate with one of everything the bridge binds.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

/// The most tags a note may have.
pub const MAX_TAGS: usize = 4;
pub const GREETING: &str = "hello";

/// A point: `Copy`, all fields public.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const ORIGIN: Point = Point { x: 0.0, y: 0.0 };
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
    pub fn length(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn plus(self, other: Point) -> Point {
        Point { x: self.x + other.x, y: self.y + other.y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    Low,
    High,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Empty,
    Circle(f64),
    Rect { w: f64, h: f64 },
    Named(String, Option<Point>),
}

impl Shape {
    pub fn area(&self) -> f64 {
        match self {
            Shape::Circle(r) => 3.0 * r * r,
            Shape::Rect { w, h } => w * h,
            _ => 0.0,
        }
    }
}

/// Why a note was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum NoteError {
    Empty,
    TooManyTags(usize),
}

impl fmt::Display for NoteError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            NoteError::Empty => write!(f, "the note is empty"),
            NoteError::TooManyTags(n) => write!(f, "{n} tags are too many"),
        }
    }
}
impl std::error::Error for NoteError {}

/// Something that speaks.
pub trait Speak {
    /// Its name.
    fn name(&self) -> String;
    fn loud(&self, times: usize) -> String {
        vec![self.name().to_uppercase(); times].join(" ")
    }
}

/// A note with tags.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Note {
    pub title: String,
    pub stars: u32,
    tags: Vec<String>,
}

impl Note {
    pub fn new(title: &str) -> Result<Note, NoteError> {
        if title.is_empty() {
            Err(NoteError::Empty)
        } else {
            Ok(Note { title: title.into(), stars: 0, tags: vec![] })
        }
    }
    /// Adds a tag.
    pub fn tag(&mut self, tag: &str) -> &mut Self {
        self.tags.push(tag.to_string());
        self
    }
    pub fn with_stars(mut self, n: u32) -> Self {
        self.stars = n;
        self
    }
    pub fn tags(&self) -> &[String] {
        &self.tags
    }
    pub fn check(&self) -> Result<usize, NoteError> {
        if self.tags.len() > MAX_TAGS {
            Err(NoteError::TooManyTags(self.tags.len()))
        } else {
            Ok(self.tags.len())
        }
    }
    pub fn longest(&self) -> Option<&str> {
        self.tags.iter().map(|s| s.as_str()).max_by_key(|s| s.len())
    }
    pub fn iter(&self) -> impl Iterator<Item = &str> + '_ {
        self.tags.iter().map(|s| s.as_str())
    }
    pub fn into_title(self) -> String {
        self.title
    }
}

impl Speak for Note {
    fn name(&self) -> String {
        self.title.clone()
    }
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} ({})", self.title, self.tags.join(","))
    }
}

/// Notes by title.
#[derive(Default)]
pub struct Book {
    notes: Vec<Note>,
}

impl Book {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(&mut self, note: Note) {
        self.notes.push(note);
    }
    pub fn first(&self) -> Option<&Note> {
        self.notes.first()
    }
    pub fn find_mut(&mut self, title: &str) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.title == title)
    }
    pub fn all(&self) -> Vec<&Note> {
        self.notes.iter().collect()
    }
    pub fn take_all(self) -> Vec<Note> {
        self.notes
    }
    pub fn len(&self) -> usize {
        self.notes.len()
    }
    pub fn pages(&self) -> Pages<'_> {
        Pages { book: self, at: 0 }
    }
}

pub struct Pages<'a> {
    book: &'a Book,
    at: usize,
}

impl<'a> Iterator for Pages<'a> {
    type Item = &'a Note;
    fn next(&mut self) -> Option<&'a Note> {
        self.at += 1;
        self.book.notes.get(self.at - 1)
    }
}

/// Splits a text it borrows.
pub struct Words<'t> {
    text: &'t str,
}

impl<'t> Words<'t> {
    pub fn new(text: &'t str) -> Self {
        Words { text }
    }
    pub fn count(&self) -> usize {
        self.text.split_whitespace().count()
    }
    pub fn list(&self) -> Vec<&'t str> {
        self.text.split_whitespace().collect()
    }
}

/// Not `Send`.
pub struct Local {
    count: std::rc::Rc<std::cell::Cell<i32>>,
}

impl Local {
    pub fn new() -> Self {
        Local { count: Default::default() }
    }
    pub fn bump(&self) -> i32 {
        self.count.set(self.count.get() + 1);
        self.count.get()
    }
}

/// A stack of anything.
pub struct Stack<T> {
    items: Vec<T>,
}

impl<T: Clone> Stack<T> {
    pub fn new() -> Self {
        Stack { items: Vec::new() }
    }
    pub fn push(&mut self, item: T) {
        self.items.push(item);
    }
    pub fn pop(&mut self) -> Option<T> {
        self.items.pop()
    }
    pub fn items(&self) -> &[T] {
        &self.items
    }
}

pub type Names = Stack<String>;

mod hidden {
    /// Comes from a private module.
    pub struct Token(pub i32);
    impl Token {
        pub fn twice(&self) -> i32 {
            self.0 * 2
        }
    }
    pub fn token(n: i32) -> Token {
        Token(n)
    }
}
pub use hidden::{token, Token};

pub fn sum(xs: &[f64]) -> f64 {
    xs.iter().sum()
}
pub fn double(xs: &mut [i32]) {
    for x in xs {
        *x *= 2;
    }
}
pub fn sorted(mut xs: Vec<i64>) -> Vec<i64> {
    xs.sort();
    xs
}
pub fn push_all(xs: &mut Vec<String>, n: usize) {
    for i in 0..n {
        xs.push(format!("n{i}"));
    }
}
pub fn join(xs: &[&str], sep: &str) -> String {
    xs.join(sep)
}
pub fn words(s: &str) -> HashMap<String, usize> {
    let mut m = HashMap::new();
    for w in s.split_whitespace() {
        *m.entry(w.to_string()).or_insert(0) += 1;
    }
    m
}
pub fn invert(m: &BTreeMap<String, i32>) -> BTreeMap<i32, String> {
    m.iter().map(|(k, v)| (*v, k.clone())).collect()
}
pub fn unique(xs: Vec<i32>) -> HashSet<i32> {
    xs.into_iter().collect()
}
pub fn min_max(xs: &[i64]) -> Option<(i64, i64)> {
    Some((*xs.iter().min()?, *xs.iter().max()?))
}
pub fn rgb(v: [u8; 3]) -> [u8; 3] {
    [v[2], v[1], v[0]]
}
pub fn matrix(n: usize) -> Vec<Vec<f64>> {
    (0..n).map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect()).collect()
}
pub fn grow(s: Shape) -> Shape {
    match s {
        Shape::Circle(r) => Shape::Circle(r * 2.0),
        Shape::Named(n, _) => Shape::Named(n, Some(Point { x: 1.0, y: 2.0 })),
        s => s,
    }
}
pub fn level(n: i32) -> Level {
    if n > 5 {
        Level::High
    } else {
        Level::Low
    }
}
pub fn wide(a: u64, b: i8) -> i128 {
    a as i128 * b as i128
}
pub fn apply(xs: Vec<i32>, f: impl Fn(i32) -> i32) -> Vec<i32> {
    xs.into_iter().map(f).collect()
}
pub fn each<F: FnMut(&str)>(s: &str, mut f: F) {
    for w in s.split(' ') {
        f(w);
    }
}
pub fn keep(notes: Vec<Note>, f: &dyn Fn(&Note) -> bool) -> Vec<Note> {
    notes.into_iter().filter(|n| f(n)).collect()
}
pub fn introduce(s: &dyn Speak) -> String {
    format!("{} / {}", s.name(), s.loud(2))
}
pub fn chorus(all: Vec<Box<dyn Speak>>) -> String {
    all.iter().map(|s| s.name()).collect::<Vec<_>>().join("+")
}
pub fn title_of(s: impl Into<String>) -> String {
    let s: String = s.into();
    format!("<{s}>")
}
pub fn exists<P: AsRef<std::path::Path>>(p: P) -> bool {
    p.as_ref().exists()
}
pub fn total(xs: impl IntoIterator<Item = i32>) -> i32 {
    xs.into_iter().sum()
}
pub fn largest<T: PartialOrd + Copy>(xs: &[T]) -> Option<T> {
    let mut it = xs.iter();
    let mut m = *it.next()?;
    for x in it {
        if *x > m {
            m = *x;
        }
    }
    Some(m)
}
pub fn upto(n: u32) -> impl Iterator<Item = u32> {
    0..n
}
pub async fn later(n: i32) -> i32 {
    n + 1
}
pub fn read(p: &str) -> Result<String, std::io::Error> {
    std::fs::read_to_string(p)
}
pub fn boxed(n: i32) -> Result<i32, Box<dyn std::error::Error>> {
    if n < 0 {
        Err("negative".into())
    } else {
        Ok(n)
    }
}
pub fn kind(e: &std::io::Error) -> String {
    format!("{:?}", e.kind())
}

static ALIVE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// How many `Bus` values are alive.
pub fn buses() -> i64 {
    ALIVE.load(std::sync::atomic::Ordering::SeqCst)
}

/// Keeps functions, and calls them later, on any thread.
#[derive(Default)]
pub struct Bus {
    all: std::sync::Mutex<Vec<Box<dyn Fn(i64) -> i64 + Send + Sync>>>,
}

impl Bus {
    pub fn new() -> Self {
        ALIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Bus { all: Default::default() }
    }
    pub fn on(&self, f: impl Fn(i64) -> i64 + Send + Sync + 'static) {
        self.all.lock().unwrap().push(Box::new(f));
    }
    pub fn emit(&self, x: i64) -> i64 {
        self.all.lock().unwrap().iter().map(|f| f(x)).sum()
    }
    /// The same, from a thread of Rust's.
    pub fn emit_apart(&self, x: i64) -> i64 {
        std::thread::scope(|s| s.spawn(|| self.emit(x)).join().unwrap())
    }
    pub fn clear(&self) {
        self.all.lock().unwrap().clear();
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// What a pattern borrows.
pub struct Pieces<'a>(&'a str);

/// Borrows by its argument only.
pub struct Later<I> {
    pieces: I,
}

impl<'a> Later<Pieces<'a>> {
    pub fn text(&self) -> String {
        format!("[{}]", self.pieces.0)
    }
}

pub fn pieces(pattern: &str) -> Later<Pieces<'_>> {
    Later { pieces: Pieces(pattern) }
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for str {}
    impl Sealed for usize {}
    impl<T: Sealed + ?Sized> Sealed for &T {}
}

/// Only this crate implements it.
pub trait Place: sealed::Sealed {
    #[doc(hidden)]
    fn at(&self) -> usize;
}

impl Place for str {
    fn at(&self) -> usize {
        self.len()
    }
}

impl Place for usize {
    fn at(&self) -> usize {
        *self
    }
}

impl<T: Place + ?Sized> Place for &T {
    fn at(&self) -> usize {
        (**self).at()
    }
}

pub fn place<P: Place>(p: P) -> usize {
    p.at()
}

/// Joins what can be read as text.
pub fn glue<I, S>(all: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    all.into_iter().map(|s| s.as_ref().to_string()).collect::<Vec<_>>().join("+")
}

/// A map of its own.
#[derive(Default)]
pub struct Table<K, V> {
    all: std::collections::HashMap<K, V>,
}

pub type Ages = Table<String, i64>;

impl<K: std::hash::Hash + Eq, V> Table<K, V> {
    pub fn new() -> Self {
        Table { all: std::collections::HashMap::new() }
    }
    pub fn set(&mut self, k: K, v: V) {
        self.all.insert(k, v);
    }
    pub fn get<Q>(&self, k: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: std::hash::Hash + Eq + ?Sized,
    {
        self.all.get(k)
    }
}

pub trait Zone {
    type Offset;
    fn offset(&self) -> Self::Offset;
}

#[derive(Clone, Copy)]
pub struct Utc;

impl Zone for Utc {
    type Offset = i32;
    fn offset(&self) -> i32 {
        0
    }
}

pub struct Moment<Z: Zone> {
    zone: Z,
}

pub type UtcMoment = Moment<Utc>;

impl<Z: Zone> Moment<Z> {
    pub fn offset(&self) -> Z::Offset {
        self.zone.offset()
    }
}

pub fn now() -> Moment<Utc> {
    Moment { zone: Utc }
}

pub trait Marked {}

/// Rust refuses the bridge's call, which gives an `i64`.
pub fn marked(n: impl Into<i64> + Marked) -> i64 {
    n.into()
}

/// Gives itself inside itself.
pub trait Reuse {
    fn by_ref(&mut self) -> By<'_, Self>
    where
        Self: Sized,
    {
        By(self)
    }
}

pub struct By<'a, R: ?Sized>(&'a mut R);

impl<R: Reuse + ?Sized> Reuse for By<'_, R> {}

impl Reuse for Utc {}
