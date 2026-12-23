//! Find and replace for the Drafting Board: case-insensitive, as VB's
//! RichTextBox `Find` is, and wrapping round to the start (`Find_Click`,
//! `FindNext_Click`). Positions are byte offsets into the text.

use std::ops::Range;

/// Where `needle` next occurs at or after byte `from`, wrapping round to
/// the start if it doesn't occur after it. Letters match in either case.
pub fn find(text: &str, needle: &str, from: usize) -> Option<Range<usize>> {
    if needle.is_empty() {
        return None;
    }
    let from = floor_char_boundary(text, from.min(text.len()));
    find_from(text, needle, from).or_else(|| find_from(text, needle, 0))
}

fn find_from(text: &str, needle: &str, from: usize) -> Option<Range<usize>> {
    let want: Vec<char> = needle.chars().collect();
    text[from..].char_indices().find_map(|(i, _)| {
        let start = from + i;
        let mut chars = text[start..].char_indices();
        let mut end = start;
        for &w in &want {
            match chars.next() {
                Some((off, c)) if same_letter(c, w) => end = start + off + c.len_utf8(),
                _ => return None,
            }
        }
        Some(start..end)
    })
}

fn same_letter(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// Replaces every occurrence of `needle` (either case) with `replacement`.
/// Returns the new text and how many were replaced.
pub fn replace_all(text: &str, needle: &str, replacement: &str) -> (String, usize) {
    if needle.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut count = 0;
    while let Some(r) = find_from(text, needle, at) {
        out.push_str(&text[at..r.start]);
        out.push_str(replacement);
        at = r.end;
        count += 1;
        if at >= text.len() {
            break;
        }
    }
    out.push_str(&text[at..]);
    (out, count)
}

fn floor_char_boundary(text: &str, mut i: usize) -> usize {
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The byte offset of character `chars` (GTK text offsets count
/// characters).
pub fn byte_offset(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

/// The character offset of byte `byte`.
pub fn char_offset(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_in_either_case_from_a_position() {
        let t = "main: aim' recall 5 + AIM' store main jump";
        assert_eq!(find(t, "aim'", 0), Some(6..10));
        assert_eq!(find(t, "aim'", 7), Some(22..26));
        assert_eq!(find(t, "MAIN", 1), Some(33..37));
    }

    #[test]
    fn wraps_round_to_the_start() {
        let t = "fire' store fire' store";
        assert_eq!(find(t, "fire", 13), Some(0..4));
        assert_eq!(find(t, "missing", 0), None);
        assert_eq!(find(t, "", 0), None);
        assert_eq!(find(t, "store", 999), Some(6..11));
    }

    #[test]
    fn non_ascii_text() {
        let t = "{Arachnée} é aim";
        assert_eq!(find(t, "AIM", 0), Some(15..18));
        assert_eq!(find(t, "É", 0), Some(7..9));
        assert_eq!(find(t, "é", 9), Some(12..14));
    }

    #[test]
    fn replaces_every_occurrence() {
        assert_eq!(
            replace_all("a b A c a", "a", "x"),
            ("x b x c x".to_string(), 3)
        );
        assert_eq!(replace_all("aaa", "aa", "b"), ("ba".to_string(), 1));
        assert_eq!(replace_all("abc", "", "x"), ("abc".to_string(), 0));
        assert_eq!(replace_all("abc", "z", "x"), ("abc".to_string(), 0));
    }

    #[test]
    fn offsets_convert_between_bytes_and_chars() {
        let t = "é a";
        assert_eq!(byte_offset(t, 2), 3);
        assert_eq!(char_offset(t, 3), 2);
        assert_eq!(byte_offset(t, 99), t.len());
    }
}
