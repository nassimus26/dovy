// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The useless tests that can go (chapter 32.13). The path a test never
//! takes still counts where the two meet, so code after it that surely
//! breaks a condition may be refused only once the test is gone. The
//! program is checked without the tests before they are removed, and a
//! test whose removal brings an error stays. The compiler written in Dovy
//! does the same (`compiler/src/lsp.dovy`).

use dovy_hir::{Diagnostic, Hir};

use super::Project;
use super::actions::Edit;
use super::known;

impl Project {
    /// The program with `texts` for its files.
    pub(super) fn run(&mut self, texts: &[String]) -> (Hir, Vec<Diagnostic>) {
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        // The schema the project's migrations build, as a build gives it:
        // a query naming a table or a column that does not exist is
        // reported in the editor, before anything is compiled (24.6).
        dovy_hir::schema::set_migrations(self.unit.migrations.clone());
        self.session.check(&refs)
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
