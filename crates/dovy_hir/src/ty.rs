// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Types as the checker sees them.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdtId(pub u32);

/// A type built from other types, interned in [`crate::Hir::types`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TyId(pub u32);

/// A type parameter, numbered across the whole package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ParamId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntTy {
    pub fn bits(self) -> u32 {
        match self {
            IntTy::I8 | IntTy::U8 => 8,
            IntTy::I16 | IntTy::U16 => 16,
            IntTy::I32 | IntTy::U32 => 32,
            IntTy::I64 | IntTy::U64 => 64,
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64)
    }

    pub fn min(self) -> i128 {
        if self.signed() { -(1i128 << (self.bits() - 1)) } else { 0 }
    }

    pub fn max(self) -> i128 {
        if self.signed() { (1i128 << (self.bits() - 1)) - 1 } else { (1i128 << self.bits()) - 1 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FloatTy {
    F32,
    F64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ty {
    Unit,
    /// The type of expressions that do not complete. A subtype of every type.
    Never,
    Bool,
    Char,
    Str,
    Int(IntTy),
    Float(FloatTy),
    /// A `value`, `class` or `enum` declared in the program.
    Adt(AdtId),
    /// `T?`: a `T`, or null.
    Nullable(TyId),
    /// A generic type with its arguments: `Box<Int>`.
    App(TyId),
    /// A type parameter, inside the generic declaration that has it.
    Param(ParamId),
    /// A trait used as a type: any type that implements it, boxed, with
    /// calls sent through its method table (chapter 5.8).
    Dyn(TyId),
    /// A function type `(A, B) -> R`: a lambda, with what it captured.
    Fn(TyId),
    /// The type of `null` before it meets the nullable type it becomes.
    Null,
    /// The type of an expression that already has an error; it matches
    /// anything, so one mistake gives one message.
    Error,
}

impl Ty {
    pub const INT: Ty = Ty::Int(IntTy::I64);
    pub const FLOAT: Ty = Ty::Float(FloatTy::F64);

    pub fn is_numeric(self) -> bool {
        matches!(self, Ty::Int(_) | Ty::Float(_))
    }

    /// The primitive named `name`, as written in a type or a conversion.
    pub fn primitive(name: &str) -> Option<Ty> {
        Some(match name {
            "Bool" => Ty::Bool,
            "Char" => Ty::Char,
            "String" => Ty::Str,
            "Unit" => Ty::Unit,
            "Never" => Ty::Never,
            "Int" | "i64" => Ty::INT,
            "i8" => Ty::Int(IntTy::I8),
            "i16" => Ty::Int(IntTy::I16),
            "i32" => Ty::Int(IntTy::I32),
            "u8" => Ty::Int(IntTy::U8),
            "u16" => Ty::Int(IntTy::U16),
            "u32" => Ty::Int(IntTy::U32),
            "u64" => Ty::Int(IntTy::U64),
            "Float" | "f64" => Ty::FLOAT,
            "f32" => Ty::Float(FloatTy::F32),
            _ => return None,
        })
    }
}

/// Displays a type, with the names of declared types.
pub struct TyDisplay<'a> {
    pub ty: Ty,
    pub adt_names: &'a [String],
}

impl fmt::Display for TyDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self.ty {
            Ty::Unit => "Unit",
            Ty::Never => "Never",
            Ty::Bool => "Bool",
            Ty::Char => "Char",
            Ty::Str => "String",
            Ty::Int(IntTy::I64) => "Int",
            Ty::Int(IntTy::I8) => "i8",
            Ty::Int(IntTy::I16) => "i16",
            Ty::Int(IntTy::I32) => "i32",
            Ty::Int(IntTy::U8) => "u8",
            Ty::Int(IntTy::U16) => "u16",
            Ty::Int(IntTy::U32) => "u32",
            Ty::Int(IntTy::U64) => "u64",
            Ty::Float(FloatTy::F64) => "f64",
            Ty::Float(FloatTy::F32) => "f32",
            Ty::Adt(id) => return f.write_str(&self.adt_names[id.0 as usize]),
            Ty::Nullable(_) | Ty::App(_) | Ty::Param(_) | Ty::Dyn(_) | Ty::Fn(_) => "{compound}",
            Ty::Null => "Null",
            Ty::Error => "{error}",
        };
        f.write_str(s)
    }
}
