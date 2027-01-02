// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The useless tests that can go (chapter 32.13). The path a test never
//! takes still counts where the two meet, so code after it that surely
//! breaks a condition may be refused only once the test is gone. The
//! program is checked without the tests before they are removed, and a
//! test whose removal brings an error stays. The compiler written in Dovy
//! does the same (`src/compiler/src/lsp.dovy`).
//!
//! A rename is tried the same way: one that brings an error is refused.

use std::time::Duration;

use dovy_hir::incremental::Session;
use dovy_hir::{Diagnostic, Hir};
use dovy_syntax::TextRange;

use super::Project;
use super::actions::Edit;
use super::known;

/// The program with `texts` for its files.
pub(super) fn check(
    session: &mut Session,
    migrations: &[(String, String)],
    texts: &[String],
) -> (Hir, Vec<Diagnostic>) {
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    // The schema the project's migrations build, as a build gives it: a
    // query naming a table or a column that does not exist is reported in
    // the editor, before anything is compiled (24.6).
    dovy_hir::schema::set_migrations(migrations.to_vec());
    session.check(&refs)
}

impl Project {
    /// The program with `texts` for its files.
    pub(super) fn run(&mut self, texts: &[String]) -> (Hir, Vec<Diagnostic>) {
        check(&mut self.session, &self.unit.migrations, texts)
    }

    /// Those of `tests`, problems of `file`, that can go together. With
    /// `sure`, the program has to do surely the same after it.
    pub(super) fn removable(&mut self, file: usize, tests: &[usize], sure: bool) -> Removable {
        let key = (file, tests.to_vec(), sure);
        if let Some(found) = self.tried.get(&key) {
            return found.clone();
        }
        let mut found = Removable::default();
        self.keep_going(file, &mut found, tests, sure);
        self.tried.insert(key, found.clone());
        found
    }

    /// Adds to `found` those of `group` that can go with it.
    fn keep_going(&mut self, file: usize, found: &mut Removable, group: &[usize], sure: bool) {
        if group.is_empty() {
            return;
        }
        let all: Vec<usize> = found.tests.iter().chain(group).copied().collect();
        match self.trial(file, &all, sure) {
            Trial::Goes => found.tests = all,
            _ if group.len() > 1 => {
                let (first, second) = group.split_at(group.len() / 2);
                self.keep_going(file, found, first, sure);
                self.keep_going(file, found, second, sure);
            }
            Trial::Fails => found.needed.extend(group),
            Trial::Stays => {}
        }
    }

    /// The program without `tests`.
    fn trial(&mut self, file: usize, tests: &[usize], sure: bool) -> Trial {
        let Some(a) = &self.analysis else { return Trial::Stays };
        let cleaned = known::without(a, file, tests.iter().map(|&i| &self.problems[i]));
        // Two tests that can each go alone may not go together: in
        // `f() or (a and b)`, one of them has to stay.
        let Some(cleaned) = cleaned.filter(|c| c.whole && (c.same || !sure)) else { return Trial::Stays };
        // The prelude is the last of the files, and no text of the unit.
        let mut texts: Vec<String> = a.files[..a.files.len() - 1].iter().map(|f| f.text.clone()).collect();
        let had = a.diags.len();
        edited(&mut texts[file], cleaned.edits);
        if self.run(&texts).1.len() <= had { Trial::Goes } else { Trial::Fails }
    }

    /// What the program says once each of `places` is written `new`.
    pub(super) fn renames(&mut self, places: &[(usize, TextRange)], new: &str) -> Renames {
        if self.took > MOST {
            return Renames::Untried;
        }
        let Some(a) = &self.analysis else { return Renames::Untried };
        let mut texts: Vec<String> = a.files[..a.files.len() - 1].iter().map(|f| f.text.clone()).collect();
        let mut edits: Vec<Vec<TextRange>> = vec![Vec::new(); texts.len()];
        for (file, r) in places {
            edits[*file].push(*r);
        }
        for (file, text) in texts.iter_mut().enumerate() {
            edits[file].sort_by_key(|r| r.start());
            edited(text, edits[file].iter().map(|r| (file, *r, new.to_string())).collect());
        }
        let had: Vec<(usize, usize)> = a.diags.iter().map(|d| (d.file, usize::from(d.range.start()))).collect();
        // Where a place of the renamed text was before.
        let before = |file: usize, at: usize| {
            let mut moved = 0isize;
            for r in edits.get(file).into_iter().flatten() {
                let grown = new.len() as isize - usize::from(r.len()) as isize;
                if (usize::from(r.end()) as isize + moved + grown) <= at as isize {
                    moved += grown;
                }
            }
            (at as isize - moved) as usize
        };
        let displays: Vec<String> = a.files.iter().map(|f| f.display.clone()).collect();
        let found = self.run(&texts).1;
        let mut added: Vec<(usize, usize, &str)> = found
            .iter()
            .map(|d| (d.file, usize::from(d.range.start()), d.message.as_str()))
            .filter(|(file, at, _)| !had.contains(&(*file, before(*file, *at))))
            .collect();
        added.sort_unstable();
        let Some((file, at, message)) = added.first() else { return Renames::Goes };
        let text = texts.get(*file).map_or("", |t| &t[..(*at).min(t.len())]);
        let line = text.matches('\n').count() + 1;
        let column = text.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        Renames::Breaks(format!("{}:{line}:{column}: {message}", displays[*file]))
    }

    /// The edits of `file` that remove `tests`.
    pub(super) fn without(&self, file: usize, tests: &[usize]) -> Vec<Edit> {
        let of = |a| known::without(a, file, tests.iter().map(|&i| &self.problems[i]));
        self.analysis.as_ref().and_then(of).map_or(Vec::new(), |found| found.edits)
    }
}

/// The tests that can go together, and those that cannot because the
/// program has an error without them.
#[derive(Clone, Default)]
pub struct Removable {
    pub tests: Vec<usize>,
    pub needed: Vec<usize>,
}

/// A project whose check takes longer is not checked again for a rename.
const MOST: Duration = Duration::from_secs(2);

/// What a rename does to the program.
pub enum Renames {
    Goes,
    /// Its first new error, with where.
    Breaks(String),
    /// The program takes too long to check.
    Untried,
}

enum Trial {
    Goes,
    /// The program has an error without them.
    Fails,
    /// One of them stays, or someone has to look at the result.
    Stays,
}

/// Applies the edits of one file to its text.
pub fn edited(text: &mut String, mut edits: Vec<Edit>) {
    edits.sort_by_key(|e| std::cmp::Reverse(e.1.start()));
    for (_, r, new) in edits {
        text.replace_range(std::ops::Range::<usize>::from(r), &new);
    }
}
