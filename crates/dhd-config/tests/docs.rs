//! The reference pages of the wiki, and the example config, are checked
//! against what they describe: an action, a part of the window or a config
//! key that is added without a word about it fails here.

use std::fs;
use std::path::Path;

use dhd_config::Action;
use dhd_config::look::PARTS;

fn read(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn every_action_is_in_the_keys_page_and_the_example_config() {
    let keys = read("wiki/Keys.md");
    let example = read("config.example.toml");
    let words: Vec<&str> = example
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .collect();
    let mut missing = Vec::new();
    for action in Action::ALL {
        let name = action.name();
        // In a table row of its own, with what it does and its keys.
        let row = format!("| `{name}` |");
        if !keys.lines().any(|line| line.starts_with(&row)) {
            missing.push(format!("wiki/Keys.md has no row for `{name}`"));
        }
        if !words.contains(&name) {
            missing.push(format!("config.example.toml does not list {name}"));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn every_part_and_state_is_in_the_theme_reference() {
    let reference = read("wiki/Theme-reference.md");
    let mut missing = Vec::new();
    for part in PARTS {
        let selector: Vec<String> = part.path.iter().map(|class| format!(".{class}")).collect();
        let selector = selector.join(" ");
        let row = format!("| `{selector}` |");
        let Some(line) = reference.lines().find(|line| line.starts_with(&row)) else {
            missing.push(format!("no row for `{selector}`"));
            continue;
        };
        // The third column is the states.
        let states = line.split('|').nth(3).unwrap_or_default();
        for state in part.states {
            if !states.contains(&format!("`{state}`")) {
                missing.push(format!("`{selector}` does not list the state `{state}`"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "wiki/Theme-reference.md:\n{}",
        missing.join("\n")
    );
}

/// The keys the example config sets or shows commented out, and its
/// sections.
fn example_keys(example: &str) -> Vec<String> {
    let simple = |word: &str| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.')
    };
    let mut keys = Vec::new();
    for line in example.lines() {
        let line = line.strip_prefix('#').unwrap_or(line);
        let line = line.strip_prefix(' ').unwrap_or(line);
        if let Some(section) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            if simple(section) {
                keys.push(format!("[{section}]"));
            }
        } else if let Some((key, _)) = line.split_once(" = ")
            && simple(key)
        {
            keys.push(key.to_string());
        }
    }
    keys.sort();
    keys.dedup();
    keys
}

#[test]
fn every_config_key_is_in_the_configuration_page() {
    let example = read("config.example.toml");
    let page = read("wiki/Configuration.md");
    let keys = example_keys(&example);
    assert!(keys.len() > 30, "the example config was not read: {keys:?}");
    let missing: Vec<&String> = keys
        .iter()
        .filter(|key| !page.contains(&format!("`{key}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "wiki/Configuration.md says nothing of: {missing:?}"
    );
}

#[test]
fn the_pages_link_only_to_pages_that_are_there() {
    let wiki = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wiki");
    let mut broken = Vec::new();
    let mut pages = 0;
    for entry in fs::read_dir(&wiki).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "md") {
            continue;
        }
        pages += 1;
        let text = fs::read_to_string(&path).unwrap();
        // Links between pages are written `](Page.md)` or `](Page.md#part)`.
        for (at, _) in text.match_indices("](") {
            let target: String = text[at + 2..]
                .chars()
                .take_while(|c| *c != ')' && *c != '#')
                .collect();
            if target.ends_with(".md") && !target.contains('/') && !wiki.join(&target).exists() {
                broken.push(format!(
                    "{} links to {target}",
                    path.file_name().unwrap().to_string_lossy()
                ));
            }
        }
    }
    assert!(
        pages >= 20,
        "only {pages} pages found in {}",
        wiki.display()
    );
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
