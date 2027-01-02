// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the last recording says of each source line (chapter 20.9), for
//! the inlay hints of `dovy lsp`: the editor names a `.dovyrec` file with
//! the command `dovy.profile.annotate`, `dovy-monitor` reads it, and each
//! line of the project that was seen gets its share of the time, or of the
//! bytes. A line that was changed since the program was built gets nothing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// The commands of `workspace/executeCommand`.
pub const ANNOTATE: &str = "dovy.profile.annotate";
pub const CLEAR: &str = "dovy.profile.clear";

/// What is shown at the end of a line, and when the mouse is on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub label: String,
    pub tooltip: String,
}

/// A source file as it was when the program was built.
struct Source {
    text: String,
    /// By line, from 0.
    notes: BTreeMap<usize, Note>,
}

/// The lines of a recording.
pub struct Annotations {
    sources: HashMap<PathBuf, Source>,
    /// Files of the recording that were written after the program was
    /// built: which line is which is not known.
    pub changed: Vec<PathBuf>,
}

impl Annotations {
    /// Read the recording that `request` names: `path`, `built` (when the
    /// program was built, in milliseconds since 1970; else the files must
    /// be older than the recording's start) and `bases` (directories that
    /// its places may be relative to, besides those above the recording).
    pub fn read(request: &Value) -> Result<Annotations, String> {
        let path = request["path"].as_str().ok_or("`path` names no recording")?;
        let file = Path::new(path);
        let written = std::fs::metadata(file)
            .and_then(|m| m.modified())
            .map_err(|e| format!("cannot read the recording {path}: {e}"))?;
        let recorder = crate::serve::recorder()?;
        let out = Command::new(&recorder)
            .args(["profile", "export", path, "--format", "json", "-o", "-"])
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {}: {e}", recorder.display()))?;
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            return Err(format!("cannot read the recording {path}: {}", said.trim().trim_start_matches("error: ")));
        }
        let view: Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| format!("cannot read what the recorder says of {path}: {e}"))?;
        let built = match request["built"].as_u64() {
            Some(ms) => UNIX_EPOCH + Duration::from_millis(ms),
            None => {
                let took = Duration::from_nanos(view["nanos"].as_u64().unwrap_or(0));
                written.checked_sub(took).unwrap_or(UNIX_EPOCH)
            }
        };
        let mut bases: Vec<PathBuf> =
            file.ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf).collect();
        bases.extend(request["bases"].as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from));
        Ok(Annotations::of(&view, &bases, built, &file.file_name().unwrap_or_default().to_string_lossy()))
    }

    /// The lines of `view`, the recorder's JSON.
    fn of(view: &Value, bases: &[PathBuf], built: SystemTime, name: &str) -> Annotations {
        let mut found = Annotations { sources: HashMap::new(), changed: Vec::new() };
        let graph = &view["graphs"][0];
        let unit = graph["unit"].as_str().unwrap_or("");
        let total = graph["total"].as_u64().unwrap_or(0);
        let mut files: HashMap<&str, Option<PathBuf>> = HashMap::new();
        for line in graph["own"]["lines"].as_array().into_iter().flatten() {
            let (Some(place), Some(all)) = (line["place"].as_str(), line["total"].as_u64()) else { continue };
            let Some((at, number)) = place.rsplit_once(':') else { continue };
            let Some(number) = number.parse::<usize>().ok().filter(|n| *n > 0) else { continue };
            // A share that would read `0.0%` says nothing.
            if at.starts_with('<') || tenths(all, total) == 0 {
                continue;
            }
            let path = files.entry(at).or_insert_with(|| {
                let path = super::canonical(&bases.iter().map(|b| b.join(at)).find(|p| p.is_file())?);
                let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
                // `built` has no more than milliseconds.
                if written >= built + Duration::from_millis(1) {
                    found.changed.push(path);
                    return None;
                }
                let text = std::fs::read_to_string(&path).ok()?;
                found.sources.insert(path.clone(), Source { text, notes: BTreeMap::new() });
                Some(path)
            });
            let Some(source) = path.as_ref().and_then(|p| found.sources.get_mut(p)) else { continue };
            let own = line["own"].as_u64().unwrap_or(0);
            let share = percent(all, total);
            source.notes.insert(
                number - 1,
                Note {
                    label: format!("{share} · {}", amount(all, unit)),
                    tooltip: format!(
                        "{}: {} of {}, {share}. The line itself: {}; the rest is in what it calls.\nFrom {name}",
                        graph["name"].as_str().unwrap_or(""),
                        amount(all, unit),
                        amount(total, unit),
                        amount(own, unit),
                    ),
                },
            );
        }
        found.changed.sort();
        found
    }

    /// How many lines have a note.
    pub fn count(&self) -> usize {
        self.sources.values().map(|s| s.notes.len()).sum()
    }

    /// The notes of the file at `path`, whose text is `text` now, by line
    /// from 0: those of the lines that are as they were.
    pub fn notes(&self, path: &Path, text: &str) -> Vec<(usize, &Note)> {
        let Some(source) = self.sources.get(path) else { return Vec::new() };
        let now = unchanged(&source.text, text);
        source.notes.iter().filter_map(|(line, note)| Some(((*now.get(*line)?)?, note))).collect()
    }
}

/// Where each line of `before` is in `after`: nothing for a line that was
/// changed, and for one that cannot be told from another like it.
fn unchanged(before: &str, after: &str) -> Vec<Option<usize>> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let mut found = vec![None; old.len()];
    let least = old.len().min(new.len());
    let start = (0..least).take_while(|&i| old[i] == new[i]).count();
    let end = (0..least - start).take_while(|&i| old[old.len() - 1 - i] == new[new.len() - 1 - i]).count();
    for (i, to) in found.iter_mut().enumerate() {
        if i < start {
            *to = Some(i);
        } else if i >= old.len() - end {
            *to = Some(i + new.len() - old.len());
        }
    }
    // Between the first change and the last one, a line that is there once
    // in both is known by its text, as long as the order is kept.
    let middle = (start..old.len() - end, start..new.len() - end);
    let once = |lines: &[&str], range: std::ops::Range<usize>| {
        let mut at: HashMap<String, Option<usize>> = HashMap::new();
        for i in range {
            at.entry(lines[i].to_string()).and_modify(|x| *x = None).or_insert(Some(i));
        }
        at
    };
    let (olds, news) = (once(&old, middle.0.clone()), once(&new, middle.1));
    let mut next = start;
    for i in middle.0.clone() {
        if old[i].trim().is_empty() || olds[old[i]].is_none() {
            continue;
        }
        if let Some(Some(j)) = news.get(old[i])
            && *j >= next
        {
            found[i] = Some(*j);
            next = j + 1;
        }
    }
    // A line right after a known one, the same in both, is that line.
    let mut taken: HashSet<usize> = found.iter().flatten().copied().collect();
    for i in middle.0 {
        if i > 0
            && found[i].is_none()
            && let Some(j) = found[i - 1].map(|j| j + 1)
            && new.get(j) == Some(&old[i])
            && taken.insert(j)
        {
            found[i] = Some(j);
        }
    }
    found
}

/// `part` of `total` in tenths of a percent, rounded.
fn tenths(part: u64, total: u64) -> u64 {
    (part * 1000 + total / 2).checked_div(total).unwrap_or(0)
}

fn percent(part: u64, total: u64) -> String {
    let t = tenths(part, total);
    format!("{}.{}%", t / 10, t % 10)
}

/// A time or a size as the view of a recording writes it.
fn amount(n: u64, unit: &str) -> String {
    let one = |n: u64, of: u64, name: &str| {
        let t = (n * 10 + of / 2) / of;
        format!("{}.{} {name}", t / 10, t % 10)
    };
    match unit {
        "bytes" => match n {
            0..1024 => format!("{n} B"),
            1024..0x10_0000 => one(n, 1024, "KiB"),
            0x10_0000..0x4000_0000 => one(n, 0x10_0000, "MiB"),
            _ => one(n, 0x4000_0000, "GiB"),
        },
        "nanoseconds" => match n {
            0..1_000 => format!("{n} ns"),
            1_000..1_000_000 => one(n, 1_000, "µs"),
            1_000_000..1_000_000_000 => one(n, 1_000_000, "ms"),
            _ => {
                let h = (n + 5_000_000) / 10_000_000;
                format!("{}.{:02} s", h / 100, h % 100)
            }
        },
        _ => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_followed_through_edits() {
        let old = "a\nb\nx\nc\nx\nd\n";
        assert_eq!(unchanged(old, old), (0..6).map(Some).collect::<Vec<_>>());
        // Two lines more at the top, one changed below.
        assert_eq!(unchanged(old, "1\n2\na\nB\nx\nc\nx\nd\n"), [Some(2), None, Some(4), Some(5), Some(6), Some(7)]);
        // Changes on both sides of a line that is there twice: the one
        // after a known line is known.
        assert_eq!(unchanged(old, "A\nb\nx\nc\nx\nD\n"), [None, Some(1), Some(2), Some(3), Some(4), None]);
        assert_eq!(unchanged("x\nx\n", "1\nx\n2\nx\n3\n"), [None, None]);
        assert_eq!(unchanged("a\n", ""), [None]);
        assert_eq!(unchanged("", "a\n"), Vec::<Option<usize>>::new());
    }

    #[test]
    fn amounts_read_as_in_the_view() {
        let shown: Vec<String> = [999, 1_250, 12_340_000, 1_239_999_999].map(|n| amount(n, "nanoseconds")).into();
        assert_eq!(shown, ["999 ns", "1.3 µs", "12.3 ms", "1.24 s"]);
        let shown: Vec<String> = [1023, 1536, 5 << 20, 3 << 30].map(|n| amount(n, "bytes")).into();
        assert_eq!(shown, ["1023 B", "1.5 KiB", "5.0 MiB", "3.0 GiB"]);
        assert_eq!(percent(1, 3), "33.3%");
        assert_eq!(percent(1, 0), "0.0%");
    }
}
