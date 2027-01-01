// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Positions as the Language Server Protocol counts them: a line from 0
//! and a column in UTF-16 code units (the protocol's default) or in bytes
//! (`utf-8`, when the editor offers it), against the compiler's byte
//! offsets.

/// How columns are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
}

/// Where each line of a text starts.
#[derive(Debug, Clone)]
pub struct LineIndex {
    starts: Vec<usize>,
    len: usize,
}

impl LineIndex {
    pub fn new(text: &str) -> LineIndex {
        let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        LineIndex { starts, len: text.len() }
    }

    /// The line and column of a byte offset. An offset inside a character
    /// counts from the character's start.
    pub fn position(&self, text: &str, offset: usize, enc: Encoding) -> (u32, u32) {
        let mut offset = offset.min(self.len);
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self.starts.partition_point(|&s| s <= offset) - 1;
        let start = self.starts[line];
        let col = match enc {
            Encoding::Utf8 => offset - start,
            Encoding::Utf16 => text[start..offset].chars().map(char::len_utf16).sum(),
        };
        (line as u32, col as u32)
    }

    /// The byte offset of a line and column. A column past the end of its
    /// line is the line's end (before its line break), a line past the
    /// last is the end of the text, and a column inside a character (half
    /// of a UTF-16 pair) is the character's start.
    pub fn offset(&self, text: &str, line: u32, col: u32, enc: Encoding) -> usize {
        let Some(&start) = self.starts.get(line as usize) else { return self.len };
        let end = self.starts.get(line as usize + 1).map_or(self.len, |&n| n - 1);
        let end = if end > start && text.as_bytes()[end - 1] == b'\r' { end - 1 } else { end };
        let line_text = &text[start..end];
        let col = col as usize;
        match enc {
            Encoding::Utf8 => {
                let mut at = col.min(line_text.len());
                while !line_text.is_char_boundary(at) {
                    at -= 1;
                }
                start + at
            }
            Encoding::Utf16 => {
                let mut units = 0;
                for (i, c) in line_text.char_indices() {
                    if units + c.len_utf16() > col {
                        return start + i;
                    }
                    units += c.len_utf16();
                }
                end
            }
        }
    }
}

/// The length of `s` in the encoding's units.
pub fn width(s: &str, enc: Encoding) -> u32 {
    match enc {
        Encoding::Utf8 => s.len() as u32,
        Encoding::Utf16 => s.chars().map(char::len_utf16).sum::<usize>() as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_lines_and_columns() {
        let text = "fun main() {\n    print(1)\n}\n";
        let ix = LineIndex::new(text);
        assert_eq!(ix.position(text, 0, Encoding::Utf16), (0, 0));
        assert_eq!(ix.position(text, 17, Encoding::Utf16), (1, 4));
        assert_eq!(ix.offset(text, 1, 4, Encoding::Utf16), 17);
        // The end of the text is the start of the empty last line.
        assert_eq!(ix.position(text, text.len(), Encoding::Utf16), (3, 0));
    }

    #[test]
    fn utf16_columns_count_code_units() {
        // `é` is 2 bytes and 1 UTF-16 unit; `𝄞` is 4 bytes and 2 units.
        let text = "let s = \"é𝄞x\"\n";
        let ix = LineIndex::new(text);
        let x = text.find('x').unwrap();
        assert_eq!(x, 9 + 2 + 4);
        assert_eq!(ix.position(text, x, Encoding::Utf16), (0, 9 + 1 + 2));
        assert_eq!(ix.position(text, x, Encoding::Utf8), (0, x as u32));
        assert_eq!(ix.offset(text, 0, 12, Encoding::Utf16), x);
        assert_eq!(ix.offset(text, 0, x as u32, Encoding::Utf8), x);
        // Half of the surrogate pair is the character's start.
        let clef = text.find('𝄞').unwrap();
        assert_eq!(ix.offset(text, 0, 11, Encoding::Utf16), clef);
        // Inside a character's bytes counts from its start.
        assert_eq!(ix.position(text, clef + 1, Encoding::Utf16), (0, 10));
        assert_eq!(width("é𝄞", Encoding::Utf16), 3);
        assert_eq!(width("é𝄞", Encoding::Utf8), 6);
    }

    #[test]
    fn columns_past_the_end_stop_at_the_line_break() {
        let text = "ab\r\ncd\nef";
        let ix = LineIndex::new(text);
        assert_eq!(ix.offset(text, 0, 99, Encoding::Utf16), 2);
        assert_eq!(ix.offset(text, 1, 99, Encoding::Utf8), 6);
        assert_eq!(ix.offset(text, 2, 99, Encoding::Utf16), 9);
        assert_eq!(ix.offset(text, 7, 0, Encoding::Utf16), 9);
        assert_eq!(ix.position(text, 5, Encoding::Utf16), (1, 1));
    }
}
