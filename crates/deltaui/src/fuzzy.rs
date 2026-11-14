//! Searching and ordering lists the way people expect: case and accents don't matter, typos and
//! "initials" still find things, and the best match comes first.
//!
//! ```
//! use deltaui::fuzzy;
//!
//! assert_eq!(fuzzy::fold("Über Café ß"), "uber cafe ss");
//! assert!(fuzzy::match_score("Play TV", "ptv").is_some()); // letters in order, gaps allowed
//! assert!(fuzzy::match_score("Signal", "sigmal").is_some()); // one wrong letter
//! assert_eq!(fuzzy::match_score("Signal", "xyz"), None);
//!
//! let apps = ["Maps", "Camera", "Calendar", "Clock"];
//! assert_eq!(fuzzy::rank(apps, "ca", |a| a.to_string()), ["Camera", "Calendar"]);
//! ```

/// Lowercase with accents and umlauts removed (`Ä` → `a`, `ß` → `ss`, `é` → `e`): the form
/// names are sorted, grouped and searched by. Dependency-free; a locale-aware collator (ICU)
/// would be better for sorting, but this is the same everywhere.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'á' | 'à' | 'â' | 'ã' | 'å' | 'ā' => out.push('a'),
            'ö' | 'ó' | 'ò' | 'ô' | 'õ' | 'ø' | 'ō' => out.push('o'),
            'ü' | 'ú' | 'ù' | 'û' | 'ū' => out.push('u'),
            'é' | 'è' | 'ê' | 'ë' | 'ē' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'ī' => out.push('i'),
            'ñ' | 'ń' => out.push('n'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'š' | 'ś' => out.push('s'),
            'ž' | 'ź' | 'ż' => out.push('z'),
            'ý' | 'ÿ' => out.push('y'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            _ => out.push(c),
        }
    }
    out
}

/// How well `query` matches `label`, lower is better; `None` if it doesn't. Both are
/// [folded](fold). In order of quality: a prefix of the name, the start of a word, anywhere in
/// the name, the letters in order with gaps (`ptv` finds `Play TV`), and, for queries of four
/// letters or more, one wrong or swapped letter (`sigmal`, `signla`). An empty query matches
/// everything with score 0.
pub fn match_score(label: &str, query: &str) -> Option<u32> {
    let (hay, q): (Vec<char>, Vec<char>) = (
        fold(label).chars().collect(),
        fold(query.trim()).chars().collect(),
    );
    if q.is_empty() {
        return Some(0);
    }
    if q.len() > hay.len() {
        return None;
    }
    // Exact substring: the earlier and the more word-like, the better.
    if let Some(pos) = (0..=hay.len() - q.len()).find(|&i| hay[i..i + q.len()] == q[..]) {
        let word_start = pos == 0 || !hay[pos - 1].is_alphanumeric();
        return Some(match (pos, word_start) {
            (0, _) => 0,
            (_, true) => 100 + pos as u32,
            _ => 200 + pos as u32,
        });
    }
    // The letters in order, gaps allowed: the tighter the better.
    let mut at = 0;
    let mut first = None;
    let mut last = 0;
    for &c in &q {
        match hay[at..].iter().position(|&h| h == c) {
            Some(i) => {
                first.get_or_insert(at + i);
                last = at + i;
                at += i + 1;
            }
            None => {
                at = usize::MAX;
                break;
            }
        }
    }
    if at != usize::MAX {
        let gaps = (last - first.unwrap_or(0) + 1 - q.len()) as u32;
        return Some(300 + gaps * 4 + first.unwrap_or(0) as u32);
    }
    // One typo: a wrong letter or two swapped ones somewhere in the name.
    if q.len() >= 4 {
        for pos in 0..=hay.len() - q.len() {
            let w = &hay[pos..pos + q.len()];
            let wrong = w.iter().zip(&q).filter(|(a, b)| a != b).count();
            let swapped = (0..q.len() - 1).any(|i| {
                w[i] == q[i + 1] && w[i + 1] == q[i] && w[..i] == q[..i] && w[i + 2..] == q[i + 2..]
            });
            if wrong <= 1 || swapped {
                return Some(600 + pos as u32);
            }
        }
    }
    None
}

/// The items that match `query` (see [`match_score`]), best first; items with the same score
/// keep their order. An empty query keeps everything in its order. `label` gives the text of an
/// item to match against.
pub fn rank<T>(
    items: impl IntoIterator<Item = T>,
    query: &str,
    label: impl Fn(&T) -> String,
) -> Vec<T> {
    let mut hits: Vec<(u32, T)> = items
        .into_iter()
        .filter_map(|item| match_score(&label(&item), query).map(|s| (s, item)))
        .collect();
    hits.sort_by_key(|(score, _)| *score);
    hits.into_iter().map(|(_, item)| item).collect()
}

/// The letter a name is filed under in an alphabetical list: its first letter, [folded](fold)
/// and in upper case (`Ärger` → `A`), or `#` for names that start with a digit or symbol.
pub fn group_letter(label: &str) -> char {
    fold(label.trim_start())
        .chars()
        .next()
        .filter(|c| c.is_alphabetic())
        .and_then(|c| c.to_uppercase().next())
        .unwrap_or('#')
}

/// Sorts `items` by name ([folded](fold), so `Ä` sorts as `A`) and files them under their
/// [`group_letter`]; `#` comes last.
pub fn group_by_letter<T>(
    items: impl IntoIterator<Item = T>,
    label: impl Fn(&T) -> String,
) -> Vec<(char, Vec<T>)> {
    let mut keyed: Vec<(String, String, T)> = items
        .into_iter()
        .map(|item| {
            let name = label(&item);
            (fold(&name), name.to_lowercase(), item)
        })
        .collect();
    keyed.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let mut groups: Vec<(char, Vec<T>)> = Vec::new();
    let mut symbols: Vec<T> = Vec::new();
    for (folded, _, item) in keyed {
        let letter = group_letter(&folded);
        if letter == '#' {
            symbols.push(item);
        } else if let Some((l, group)) = groups.last_mut()
            && *l == letter
        {
            group.push(item);
        } else {
            groups.push((letter, vec![item]));
        }
    }
    if !symbols.is_empty() {
        groups.push(('#', symbols));
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_accents_and_case() {
        assert_eq!(fold("Äpfel Öl Über ß Café"), "apfel ol uber ss cafe");
    }

    #[test]
    fn scores_in_order_of_quality() {
        let prefix = match_score("Signal", "sig").unwrap();
        let word = match_score("Play Signal", "sig").unwrap();
        let inside = match_score("Design", "sig").unwrap();
        let gaps = match_score("Play TV", "ptv").unwrap();
        let typo = match_score("Signal", "sigmal").unwrap();
        assert!(prefix < word && word < inside && inside < gaps && gaps < typo);
        assert_eq!(match_score("Signal", "xyz"), None);
        assert_eq!(match_score("Signal", "  "), Some(0));
        // Swapped letters.
        assert!(match_score("Signal", "signla").is_some());
        // Too short for typo tolerance.
        assert_eq!(match_score("Signal", "sx"), None);
    }

    #[test]
    fn rank_puts_the_best_first_and_is_stable() {
        let apps = ["Maps", "Camera", "Calendar", "Clock"];
        assert_eq!(rank(apps, "ca", |a| a.to_string()), ["Camera", "Calendar"]);
        assert_eq!(rank(apps, "", |a| a.to_string()), apps);
        let found = rank(["Xcamera", "Camera"], "cam", |a| a.to_string());
        assert_eq!(found, ["Camera", "Xcamera"]);
    }

    #[test]
    fn groups_by_folded_first_letter_with_symbols_last() {
        let groups = group_by_letter(
            ["Zeta", "Ärger", "apple", "1Password", "Öl", "Ozon"],
            |s| s.to_string(),
        );
        let letters: Vec<char> = groups.iter().map(|(l, _)| *l).collect();
        assert_eq!(letters, ['A', 'O', 'Z', '#']);
        assert_eq!(groups[0].1, ["apple", "Ärger"]);
        assert_eq!(groups[1].1, ["Öl", "Ozon"]);
        assert_eq!(group_letter("  élan"), 'E');
        assert_eq!(group_letter("(x)"), '#');
    }
}
