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

    /// Those of `tests`, problems of `file`, that can go together.
    pub(super) fn removable(&mut self, file: usize, tests: &[usize]) -> Vec<usize> {
        let key = (file, tests.to_vec());
        if let Some(found) = self.tried.get(&key) {
            return found.clone();
        }
        let mut kept = Vec::new();
        self.keep_going(file, &mut kept, tests);
        self.tried.insert(key, kept.clone());
        kept
    }

    /// Adds to `kept` those of `group` that can go with it.
    fn keep_going(&mut self, file: usize, kept: &mut Vec<usize>, group: &[usize]) {
        let all: Vec<usize> = kept.iter().chain(group).copied().collect();
        if group.is_empty() {
        } else if self.goes(file, &all) {
            *kept = all;
        } else if group.len() > 1 {
            let (first, second) = group.split_at(group.len() / 2);
            self.keep_going(file, kept, first);
            self.keep_going(file, kept, second);
        }
    }

    /// Whether the program has no more errors without `tests`.
    fn goes(&mut self, file: usize, tests: &[usize]) -> bool {
        let edits = self.without(file, tests);
        let Some(a) = &self.analysis else { return false };
        // The prelude is the last of the files, and no text of the unit.
        let mut texts: Vec<String> = a.files[..a.files.len() - 1].iter().map(|f| f.text.clone()).collect();
        let had = a.diags.len();
        edited(&mut texts[file], edits);
        self.run(&texts).1.len() <= had
    }

    /// The edits of `file` that remove `tests`.
    pub(super) fn without(&self, file: usize, tests: &[usize]) -> Vec<Edit> {
        let of = |a| known::without(a, file, tests.iter().map(|&i| &self.problems[i]));
        self.analysis.as_ref().and_then(of).map_or(Vec::new(), |found| found.0)
    }
}

/// Applies the edits of one file to its text.
pub fn edited(text: &mut String, mut edits: Vec<Edit>) {
    edits.sort_by_key(|e| std::cmp::Reverse(e.1.start()));
    for (_, r, new) in edits {
        text.replace_range(std::ops::Range::<usize>::from(r), &new);
    }
}
