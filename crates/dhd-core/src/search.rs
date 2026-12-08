//! Matching entry names against a search query.

use std::ops::Range;

/// Finds `query` in `name` and returns the byte range of the first match.
///
/// Matching is smart-case: a query with no uppercase letters ignores case,
/// and one with any uppercase letter must match exactly. An empty query
/// matches nothing.
pub fn find(name: &str, query: &str) -> Option<Range<usize>> {
    if query.is_empty() {
        return None;
    }
    let case_sensitive = query.chars().any(char::is_uppercase);
    let fold = |c: char| {
        if case_sensitive {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };

    let needle: Vec<char> = query.chars().map(fold).collect();
    let haystack: Vec<(usize, char)> = name.char_indices().map(|(i, c)| (i, fold(c))).collect();
    if needle.len() > haystack.len() {
        return None;
    }

    (0..=haystack.len() - needle.len())
        .find(|&start| {
            haystack[start..start + needle.len()]
                .iter()
                .map(|(_, c)| c)
                .eq(needle.iter())
        })
        .map(|start| {
            let end = haystack
                .get(start + needle.len())
                .map_or(name.len(), |(index, _)| *index);
            haystack[start].0..end
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowercase_query_ignores_case() {
        assert_eq!(find("Mission Reports", "rep"), Some(8..11));
        assert_eq!(find("README.md", "readme"), Some(0..6));
    }

    #[test]
    fn uppercase_in_query_makes_it_exact() {
        assert_eq!(find("readme.md", "README"), None);
        assert_eq!(find("README.md", "READ"), Some(0..4));
    }

    #[test]
    fn ranges_are_byte_offsets_on_char_boundaries() {
        let name = "Füße-Élan.txt";
        let range = find(name, "élan").unwrap();
        assert_eq!(&name[range], "Élan");
        let range = find(name, "ße").unwrap();
        assert_eq!(&name[range], "ße");
    }

    #[test]
    fn no_match_and_edge_cases() {
        assert_eq!(find("notes.txt", ""), None);
        assert_eq!(find("a", "ab"), None);
        assert_eq!(find("notes.txt", "xyz"), None);
        assert_eq!(find("notes.txt", "txt"), Some(6..9));
    }
}
