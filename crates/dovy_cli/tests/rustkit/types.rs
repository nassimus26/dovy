// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Generic types of every shape.

/// A stack of anything.
#[derive(Clone, PartialEq, Default)]
pub struct Stack<T> {
    items: Vec<T>,
}

pub type Names = Stack<String>;

impl<T: Clone> Stack<T> {
    /// An empty one.
    pub fn new() -> Self {
        Stack { items: Vec::new() }
    }
    pub fn of(items: Vec<T>) -> Stack<T> {
        Stack { items }
    }
    pub fn push(&mut self, item: T) -> &mut Self {
        self.items.push(item);
        self
    }
    pub fn pop(&mut self) -> Option<T> {
        self.items.pop()
    }
    pub fn items(&self) -> &[T] {
        &self.items
    }
    pub fn zip<U: Clone>(&self, other: &Stack<U>) -> Stack<(T, U)> {
        Stack { items: self.items.iter().cloned().zip(other.items.iter().cloned()).collect() }
    }
    pub fn map<U>(&self, f: impl Fn(T) -> U) -> Stack<U> {
        Stack { items: self.items.iter().cloned().map(f).collect() }
    }
}

impl<T: Ord + Clone> Stack<T> {
    pub fn largest(&self) -> Option<T> {
        self.items.iter().max().cloned()
    }
}

impl Stack<f64> {
    pub fn sum(&self) -> f64 {
        self.items.iter().sum()
    }
}

impl<T: std::fmt::Display> std::fmt::Display for Stack<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for x in &self.items {
            write!(f, "[{x}]")?;
        }
        Ok(())
    }
}

/// Something with a size.
pub trait Sized2 {
    fn size(&self) -> i64;
    fn twice(&self) -> i64 {
        self.size() * 2
    }
}

impl<T> Sized2 for Stack<T> {
    fn size(&self) -> i64 {
        self.items.len() as i64
    }
}

pub fn measure(x: &dyn Sized2) -> i64 {
    x.size()
}

pub fn numbers(n: i64) -> Stack<i64> {
    Stack { items: (1..=n).collect() }
}

pub fn total(s: &Stack<i64>) -> i64 {
    s.items.iter().sum()
}

pub fn single<T>(item: T) -> Stack<T> {
    Stack { items: vec![item] }
}

/// A value with a label anyone may change.
pub struct Labelled<T> {
    pub label: String,
    pub value: T,
    seen: u32,
}

impl<T> Labelled<T> {
    pub fn new(label: &str, value: T) -> Self {
        Labelled { label: label.into(), value, seen: 0 }
    }
    pub fn look(&mut self) -> u32 {
        self.seen += 1;
        self.seen
    }
}

/// Gives each item once.
pub struct Drain<T> {
    items: std::vec::IntoIter<T>,
}

impl<T> Drain<T> {
    pub fn over(items: Vec<T>) -> Self {
        Drain { items: items.into_iter() }
    }
}

impl<T> Iterator for Drain<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.items.next()
    }
}

/// Two types at once, one with a default.
pub struct Table<K, V, S = std::collections::hash_map::RandomState> {
    all: std::collections::HashMap<K, V, S>,
}

impl<K: std::hash::Hash + Eq, V> Table<K, V> {
    pub fn new() -> Self {
        Table { all: std::collections::HashMap::new() }
    }
}

impl<K: std::hash::Hash + Eq, V, S: std::hash::BuildHasher> Table<K, V, S> {
    pub fn set(&mut self, k: K, v: V) -> Option<V> {
        self.all.insert(k, v)
    }
    pub fn get<Q>(&self, k: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: std::hash::Hash + Eq + ?Sized,
    {
        self.all.get(k)
    }
    pub fn len(&self) -> usize {
        self.all.len()
    }
    pub fn iter(&self) -> Pairs<'_, K, V> {
        Pairs { all: self.all.iter() }
    }
}

/// Borrows from a table.
pub struct Pairs<'a, K, V> {
    all: std::collections::hash_map::Iter<'a, K, V>,
}

impl<'a, K, V> Iterator for Pairs<'a, K, V> {
    type Item = (&'a K, &'a V);
    fn next(&mut self) -> Option<Self::Item> {
        self.all.next()
    }
}

/// A plain pair stays a value.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: i64,
    pub y: i64,
}
