//! Fuzzy matching for pickers such as the command palette.

use std::ops::Range;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// One candidate that matched a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// Index of the candidate in the list that was ranked.
    pub index: usize,
    pub score: u32,
    /// Positions of the matched characters in the candidate, in ascending
    /// order, counted in characters.
    pub positions: Vec<usize>,
}

/// A reusable fuzzy matcher. Keeping one around avoids reallocating its
/// working memory on every keystroke.
pub struct Fuzzy {
    matcher: Matcher,
    chars: Vec<char>,
    indices: Vec<u32>,
}

impl Default for Fuzzy {
    fn default() -> Self {
        Self::new()
    }
}

impl Fuzzy {
    pub fn new() -> Self {
        Self::with_config(Config::DEFAULT)
    }

    /// A matcher tuned for file paths: a match right after a `/` counts as
    /// the start of a word.
    pub fn for_paths() -> Self {
        Self::with_config(Config::DEFAULT.match_paths())
    }

    fn with_config(config: Config) -> Self {
        Self {
            matcher: Matcher::new(config),
            chars: Vec::new(),
            indices: Vec::new(),
        }
    }

    /// Returns the candidates that match `query`, best first. Equal scores
    /// keep their original order, and an empty query matches everything in
    /// its original order.
    ///
    /// Words in the query are matched separately, so `del perm` finds
    /// "Delete permanently". Matching ignores case unless the query has an
    /// uppercase letter.
    pub fn rank<S: AsRef<str>>(&mut self, query: &str, candidates: &[S]) -> Vec<Match> {
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);

        let mut matches: Vec<Match> = candidates
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| {
                self.indices.clear();
                let haystack = Utf32Str::new(candidate.as_ref(), &mut self.chars);
                let score = pattern.indices(haystack, &mut self.matcher, &mut self.indices)?;
                self.indices.sort_unstable();
                self.indices.dedup();
                Some(Match {
                    index,
                    score,
                    positions: self.indices.iter().map(|&i| i as usize).collect(),
                })
            })
            .collect();

        matches.sort_by(|a, b| b.score.cmp(&a.score).then(a.index.cmp(&b.index)));
        matches
    }
}

/// Turns matched character positions into byte ranges of `text`, joining
/// neighbours, ready for highlighting.
///
/// Positions count characters. The matcher counts grapheme clusters, which
/// only differs for text with combining marks; there the highlight can be a
/// character off, which is harmless.
pub fn highlight_ranges(text: &str, positions: &[usize]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut wanted = positions.iter().copied().peekable();

    for (position, (start, c)) in text.char_indices().enumerate() {
        while wanted.next_if(|&p| p < position).is_some() {}
        if wanted.next_if_eq(&position).is_none() {
            continue;
        }
        let end = start + c.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => ranges.push(start..end),
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: [&str; 5] = [
        "Move to trash",
        "Delete permanently",
        "New folder",
        "Rename",
        "Go to parent folder",
    ];

    fn titles(matches: &[Match]) -> Vec<&'static str> {
        matches.iter().map(|m| COMMANDS[m.index]).collect()
    }

    #[test]
    fn empty_query_keeps_everything_in_order() {
        let matches = Fuzzy::new().rank("", &COMMANDS);
        assert_eq!(titles(&matches), COMMANDS);
        assert!(matches.iter().all(|m| m.positions.is_empty()));
    }

    #[test]
    fn ranks_the_closest_match_first() {
        let mut fuzzy = Fuzzy::new();
        assert_eq!(titles(&fuzzy.rank("trash", &COMMANDS)), ["Move to trash"]);
        assert_eq!(titles(&fuzzy.rank("ren", &COMMANDS))[0], "Rename");
        assert_eq!(
            titles(&fuzzy.rank("folder", &COMMANDS)),
            ["New folder", "Go to parent folder"]
        );
        assert!(fuzzy.rank("zzz", &COMMANDS).is_empty());
    }

    #[test]
    fn path_matcher_prefers_the_start_of_a_path_segment() {
        let paths = ["notes/domain.rs", "deep/er/src/main.rs", "main.rs"];
        let found = Fuzzy::for_paths().rank("main", &paths);
        let order: Vec<&str> = found.iter().map(|m| paths[m.index]).collect();
        // "main" after a slash beats "main" inside "domain"; equal scores
        // keep the order they were given in.
        assert_eq!(order, ["deep/er/src/main.rs", "main.rs", "notes/domain.rs"]);
    }

    /// Run with `cargo test -p dhd-core --release -- --ignored --nocapture
    /// ranks_a_large_tree` to see how long one keystroke costs.
    #[test]
    #[ignore = "timing check, not a correctness test"]
    fn ranks_a_large_tree_quickly() {
        let paths: Vec<String> = (0..100_000)
            .map(|n| format!("project-{}/src/module_{}/file_{n}.rs", n % 97, n % 13))
            .collect();
        let mut fuzzy = Fuzzy::for_paths();
        for query in ["f", "mod9 file", "project-12/src file_4242"] {
            let started = std::time::Instant::now();
            let found = fuzzy.rank(query, &paths);
            println!(
                "{query:?}: {} matches in {:?}",
                found.len(),
                started.elapsed()
            );
        }
    }

    #[test]
    fn words_match_separately_and_skip_letters() {
        let mut fuzzy = Fuzzy::new();
        assert_eq!(
            titles(&fuzzy.rank("perm del", &COMMANDS)),
            ["Delete permanently"]
        );
        assert_eq!(titles(&fuzzy.rank("nwfl", &COMMANDS)), ["New folder"]);
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn positions_become_merged_byte_ranges() {
        let mut fuzzy = Fuzzy::new();
        let found = &fuzzy.rank("trash", &COMMANDS)[0];
        assert_eq!(found.positions, [8, 9, 10, 11, 12]);
        assert_eq!(highlight_ranges("Move to trash", &found.positions), [8..13]);

        assert_eq!(
            highlight_ranges("abcdef", &[0, 1, 3, 5]),
            [0..2, 3..4, 5..6]
        );
        assert_eq!(highlight_ranges("Élan vital", &[0, 5]), [0..2, 6..7]);
        assert_eq!(highlight_ranges("abc", &[7]), Vec::<Range<usize>>::new());
    }
}
