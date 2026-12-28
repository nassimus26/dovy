// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A path in a pattern that names a type, a type with a condition or a
//! constant (chapter 22.7): `ports.Port`, `sql.DbError`, `Outer.Inner`. One
//! that names a variant, `Shape.Circle`, is read by `pattern.rs`.

use super::*;
use crate::{PatId, PatKind};

/// The names of a path, each with its place.
pub(super) type Names = [(String, TextRange)];

/// The names of the path written in the pattern `node`.
pub(super) fn path_names(node: &SyntaxNode) -> Vec<(String, TextRange)> {
    child(node, PATH)
        .map(|p| {
            p.children().filter(|n| n.kind() == NAME_REF).map(|n| (n.text().to_string(), n.text_range())).collect()
        })
        .unwrap_or_default()
}

/// `Outer.Inner`, as it is written.
pub(super) fn names_of(segs: &Names) -> String {
    segs.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(".")
}

impl BodyCk<'_> {
    /// The declaration that a path of two names or more reaches, from a type
    /// in scope or from a package. None where it is a variant, or nothing.
    pub(super) fn path_item(&self, segs: &Names) -> Option<Item> {
        let [(first, _), (second, _), ..] = segs else { return None };
        let (mut at, rest) = match self.cx.lookup_scoped(self.file, first, self.self_adt) {
            Some(outer) => (outer, &segs[1..]),
            None => {
                let pkg = self.cx.pkgs.alias(self.file, first)?;
                (self.cx.seen_item(self.file, pkg, second)?, &segs[2..])
            }
        };
        for (name, _) in rest {
            at = self.cx.nested_of(at, name)?;
        }
        Some(at)
    }

    /// Reports each type on the way of a path that is private there.
    pub(super) fn path_seen(&mut self, segs: &Names) {
        for i in 1..segs.len() {
            let outer = match i {
                1 => self.cx.lookup_scoped(self.file, &segs[0].0, self.self_adt),
                _ => self.path_item(&segs[..i]),
            };
            if let Some(outer) = outer {
                self.cx.nested_item_path(self.file, outer, &segs[i].0, segs[i].1, self.self_adt);
            }
        }
    }

    /// `geo.Point(x, y)`: the value or the class that the path of a pattern
    /// with fields names.
    pub(super) fn path_taken_apart(&mut self, item: Item, segs: &Names, ty: Ty) -> Option<(AdtId, Option<usize>)> {
        self.path_seen(segs);
        let range = segs[0].1.cover(segs[segs.len() - 1].1);
        let name = names_of(segs);
        let Item::Adt(id) = item else {
            self.error(range, format!("`{name}` is not a value or a class, so it has no fields to take apart"));
            return None;
        };
        if self.cx.hir.adt_of(ty).map(|(a, _)| a) != Some(id) {
            self.pattern_mismatch(ty, id, range);
            return None;
        }
        if self.cx.hir.adts[id.0 as usize].kind == AdtKind::Enum {
            self.error_help(range, format!("`{name}` is an enum"), "match one of its variants");
            return None;
        }
        Some((id, None))
    }

    /// The pattern of the declaration `found`, written `name` at `nrange`: a
    /// constant, a type, or a type with a condition.
    pub(super) fn item_pattern(
        &mut self,
        found: Option<Item>,
        name: &str,
        ty: Ty,
        (nrange, range): (TextRange, TextRange),
    ) -> PatId {
        match found {
            Some(Item::Const(f)) => {
                if let Some(lit) = self.const_pattern(f, name, ty, nrange) {
                    return self.alloc_pat(PatKind::Lit(lit), ty, range);
                }
            }
            Some(Item::Adt(id)) => {
                let to = self.named_type(id, nrange);
                if to != Ty::Error && self.testable(ty, to, nrange) {
                    return self.alloc_pat(PatKind::Type { target: to, bind: None }, ty, range);
                }
            }
            None if let Some(to) = Ty::primitive(name) => {
                if self.testable(ty, to, nrange) {
                    return self.alloc_pat(PatKind::Type { target: to, bind: None }, ty, range);
                }
            }
            Some(Item::Alias(id))
                if {
                    self.cx.alias_type(id);
                    self.cx.aliases[id].cond.is_some()
                } =>
            {
                if !self.cx.aliases[id].generics.is_empty() {
                    self.error_help(
                        nrange,
                        format!("`{name}` takes type arguments, so the test names them"),
                        format!("in a `match` arm: `is {name}<...>`"),
                    );
                    return self.alloc_pat(PatKind::Wild, ty, range);
                }
                let to = self.cx.alias_type(id);
                if let Some(c) = self.cx.aliases[id].cond {
                    let kind = match self.condition_pattern((ty, to, c), nrange) {
                        Some(kind) => Some(kind),
                        None => self.arm_condition((ty, to, c), None, nrange),
                    };
                    if let Some(kind) = kind {
                        return self.alloc_pat(kind, ty, range);
                    }
                }
                self.error_help(
                    nrange,
                    format!("`{name}` has a condition, which is not checked here yet"),
                    crate::conds::UNCHECKED,
                )
            }
            Some(Item::Trait(_)) => self.error_help(
                nrange,
                format!("`{name}` is a trait: a value is tested for a type, not for a trait"),
                "test for the types that implement it",
            ),
            _ if ty == Ty::Error => {}
            _ => self.error_help(
                nrange,
                format!("`{name}` is not a variant, constant or type of `{}`", self.show(ty)),
                "a name that binds the value starts with a lowercase letter",
            ),
        }
        self.alloc_pat(PatKind::Wild, ty, range)
    }
}
