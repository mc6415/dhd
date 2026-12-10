//! The fonts installed here, by family, for a list to choose one from.
//!
//! Asked of fontconfig's own `fc-list`, as drives are asked of `lsblk`:
//! it knows every folder fonts are kept in, and what the desktop has
//! hidden or added. Without it there is no list, and a font is typed.

use std::process::{Command, Stdio};

/// What `fc-list` is asked to print for each font file: the kind of file,
/// and the first of the names its family goes by.
const FORMAT: &str = "%{fontformat}\t%{family[0]}\n";

/// The kinds of font file DHD can draw text with. The rest (the old
/// bitmap fonts of X, mostly) would be listed and then not be used.
const DRAWN: [&str; 2] = ["TrueType", "CFF"];

/// The families in what `fc-list` printed under [`FORMAT`], each once, in
/// the order of a dictionary.
pub fn families(listed: &str) -> Vec<String> {
    let mut names: Vec<String> = listed
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(format, _)| DRAWN.contains(&format.trim()))
        .map(|(_, family)| family.trim().to_string())
        .filter(|family| !family.is_empty())
        .collect();
    names.sort_by(|one, other| {
        one.to_lowercase()
            .cmp(&other.to_lowercase())
            .then_with(|| one.cmp(other))
    });
    names.dedup();
    names
}

/// The families of the fonts installed here. None when `fc-list` is not
/// installed or has nothing to say.
pub fn installed() -> Vec<String> {
    Command::new("fc-list")
        .args(["--format", FORMAT])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| families(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_listed_once_each_in_order() {
        let listed = "TrueType\tNoto Sans\n\
                      TrueType\tinter\n\
                      CFF\tCantarell\n\
                      TrueType\tNoto Sans\n\
                      PCF\tMisc Fixed\n\
                      Type 1\tOld Thing\n\
                      TrueType\t\n\
                      a line of something else\n\
                      TrueType\tDejaVu Sans Mono\n";
        assert_eq!(
            families(listed),
            ["Cantarell", "DejaVu Sans Mono", "inter", "Noto Sans"]
        );
        assert!(families("").is_empty());
    }
}
