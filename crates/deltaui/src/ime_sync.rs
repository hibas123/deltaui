//! Keeps the soft keyboard's copy of a text field and the field itself in step on Android.
//!
//! Both change on threads of their own: the keyboard edits its copy while a hardware key already
//! changed the field, and hears of that a moment later. So every text sent to the keyboard has a
//! number, and what the keyboard reports names the number it was working on. A report on an older
//! text is a change to that text, not the field's new state: it is applied to what the field has
//! now.

use std::collections::VecDeque;
use std::ops::Range;

use crate::input::{byte_to_utf16, changed_part};

#[derive(Default)]
pub(crate) struct KeyboardTexts {
    last: i32,
    /// What the keyboard has or will have: the texts sent, by number, each with what the keyboard
    /// did to it since. The first is the one it reported on last.
    known: VecDeque<(i32, String)>,
}

impl KeyboardTexts {
    /// Notes a text that is about to be sent; returns its number.
    pub fn sent(&mut self, text: &str) -> i32 {
        self.last = self.last.wrapping_add(1);
        self.known.push_back((self.last, text.to_owned()));
        self.last
    }

    /// Another field is edited: what the keyboard still says about the one before is void.
    pub fn clear(&mut self) {
        self.known.clear();
    }

    /// Whether the keyboard, at `number`, has the text it was sent last.
    pub fn is_latest(&self, number: i32) -> bool {
        self.last == number
    }

    /// The keyboard made `text` with this selection (UTF-16) of the text `number`, while the
    /// field has `current` with its selection (bytes). Returns what the field shall have, or `None` if it stays.
    pub fn reported(
        &mut self,
        number: i32,
        text: &str,
        selection: (u32, u32),
        current: &str,
        current_selection: (usize, usize),
    ) -> Option<(String, (u32, u32))> {
        let at = self.known.iter().position(|(n, _)| *n == number)?;
        self.known.drain(..at);
        let base = std::mem::replace(&mut self.known[0].1, text.to_owned());
        if base == current {
            return Some((text.to_owned(), selection));
        }
        if base == text {
            // Only the selection, in a text that is no more.
            return None;
        }
        let theirs = changed_part(&base, text);
        let typed = &text[theirs.start..text.len() - (base.len() - theirs.end)];
        let ours = changed_part(&base, current);
        let ours_len = current.len() - (base.len() - ours.len());
        let start = moved(theirs.start, &ours, ours_len);
        // The end of what they replaced; something typed there in the meantime stays.
        let end = if theirs.end <= ours.start {
            theirs.end
        } else if theirs.end < ours.end {
            ours.start
        } else {
            moved(theirs.end, &ours, ours_len)
        }
        .max(start);
        let mut merged = current.to_owned();
        merged.replace_range(start..end, typed);
        // The field's caret is where the last key put it (behind a line break, say): it only
        // moves with what the keyboard changed.
        let place = |at: usize| {
            let to = if at < start || (at == start && start < end) {
                at
            } else if at < end {
                start + typed.len()
            } else {
                at - (end - start) + typed.len()
            };
            byte_to_utf16(&merged, to)
        };
        let selection = (place(current_selection.0), place(current_selection.1));
        Some((merged, selection))
    }
}

/// Where a place in the old text is after `changed` became `len` bytes long. A place inside, or
/// where something was put in, is behind it.
fn moved(at: usize, changed: &Range<usize>, len: usize) -> usize {
    if at < changed.start {
        at
    } else if at < changed.end {
        changed.start + len
    } else {
        at - changed.len() + len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_on_the_same_text_is_taken_as_it_is() {
        let mut k = KeyboardTexts::default();
        let n = k.sent("ab");
        let got = k.reported(n, "abc", (3, 3), "ab", (2, 2));
        assert_eq!(got, Some(("abc".into(), (3, 3))));
        let got = k.reported(n, "abc", (1, 1), "abc", (3, 3));
        assert_eq!(got, Some(("abc".into(), (1, 1))));
    }

    #[test]
    fn keys_typed_meanwhile_stay() {
        let mut k = KeyboardTexts::default();
        k.sent("a");
        let two = k.sent("ab");
        // The keyboard answers to "ab" while the field is at "abc" already.
        assert_eq!(k.reported(two, "ab", (2, 2), "abc", (3, 3)), None);
        // It is behind and corrects the word.
        let got = k.reported(two, "Ab", (2, 2), "abc", (3, 3));
        assert_eq!(got.unwrap().0, "Abc");
        // Both typed at the same place.
        let n = k.sent("abc");
        let got = k.reported(n, "abcü", (4, 4), "abcd", (4, 4));
        assert_eq!(got, Some(("abcdü".into(), (5, 5))));
        // What it deleted goes, what was typed behind it stays.
        let n = k.sent("one two");
        let got = k.reported(n, "one ", (4, 4), "one two!", (8, 8));
        assert_eq!(got.unwrap().0, "one !");
    }

    #[test]
    fn a_selection_moves_with_the_text() {
        let mut k = KeyboardTexts::default();
        let n = k.sent("ä end");
        let got = k.reported(n, "ä End", (5, 5), "ä the end", (7, 7));
        assert_eq!(got, Some(("ä the End".into(), (6, 6))));
        // Enter, which made the keyboard correct the last word: the caret stays in the new line.
        let n = k.sent("graph td");
        let got = k.reported(n, "graph Tee", (9, 9), "graph td\n", (9, 9));
        assert_eq!(got, Some(("graph Tee\n".into(), (10, 10))));
    }

    #[test]
    fn another_field_is_not_mixed_up() {
        let mut k = KeyboardTexts::default();
        let old = k.sent("old");
        k.clear();
        let new = k.sent("new");
        assert_eq!(k.reported(old, "older", (5, 5), "new", (3, 3)), None);
        assert!(k.is_latest(new) && !k.is_latest(old));
    }
}
