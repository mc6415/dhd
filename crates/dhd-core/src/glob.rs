//! Shell-style name patterns, as file dialogs use for their type filters.

/// Whether `name` matches `pattern` as a whole, ignoring case. `*` stands
/// for any run of characters, `?` for one, and `[abc]`, `[a-z]` or `[!abc]`
/// for one character from (or not from) a set.
pub fn matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    matches_from(&pattern, &name)
}

fn matches_from(pattern: &[char], name: &[char]) -> bool {
    let Some((first, rest)) = pattern.split_first() else {
        return name.is_empty();
    };
    match first {
        '*' => (0..=name.len()).any(|skip| matches_from(rest, &name[skip..])),
        '?' => !name.is_empty() && matches_from(rest, &name[1..]),
        '[' => match (set(rest), name.split_first()) {
            (Some((members, negated, after)), Some((c, name_rest))) => {
                (members.iter().any(|(low, high)| low <= c && c <= high) != negated)
                    && matches_from(after, name_rest)
            }
            (Some(_), None) => false,
            // No closing bracket: an ordinary character.
            (None, _) => name.first() == Some(&'[') && matches_from(rest, &name[1..]),
        },
        c => name.first() == Some(c) && matches_from(rest, &name[1..]),
    }
}

/// Reads a character set after its `[`: the ranges in it, whether it is
/// negated, and the pattern after the `]`.
#[allow(clippy::type_complexity)]
fn set(pattern: &[char]) -> Option<(Vec<(char, char)>, bool, &[char])> {
    let negated = matches!(pattern.first(), Some('!' | '^'));
    let body = &pattern[usize::from(negated)..];
    // A `]` straight after the opening is a member, not the end.
    let close = body.iter().skip(1).position(|c| *c == ']')? + 1;
    let (inside, after) = (&body[..close], &body[close + 1..]);

    let mut members = Vec::new();
    let mut index = 0;
    while index < inside.len() {
        if index + 2 < inside.len() && inside[index + 1] == '-' {
            members.push((inside[index], inside[index + 2]));
            index += 3;
        } else {
            members.push((inside[index], inside[index]));
            index += 1;
        }
    }
    Some((members, negated, after))
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn stars_and_question_marks() {
        assert!(matches("*.png", "gate.png"));
        assert!(matches("*.png", "GATE.PNG"));
        assert!(matches("*.PNG", "gate.png"));
        assert!(!matches("*.png", "gate.png.bak"));
        assert!(matches("*", ""));
        assert!(matches("*", "anything"));
        assert!(matches("report-??.txt", "report-07.txt"));
        assert!(!matches("report-??.txt", "report-7.txt"));
        assert!(matches("*a*b*", "xxaxxbxx"));
        assert!(!matches("*a*b*", "xxbxxaxx"));
        assert!(matches("Makefile", "makefile"));
        assert!(!matches("", "x"));
        assert!(matches("*.tar.*", "a.tar.gz"));
        assert!(matches("é*", "École"));
    }

    #[test]
    fn character_sets() {
        assert!(matches("*.[jJ][pP][gG]", "photo.jpg"));
        assert!(matches("img[0-9].png", "img7.png"));
        assert!(!matches("img[0-9].png", "imgx.png"));
        assert!(matches("[!.]*", "visible"));
        assert!(!matches("[!.]*", ".hidden"));
        assert!(matches("[]x]", "]"));
        assert!(matches("a[b", "a[b"), "an unclosed bracket is itself");
        assert!(!matches("[abc]", ""));
    }
}
