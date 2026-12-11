//! The look of each part of the window, as a theme's rules leave it.
//!
//! A theme may carry rules as well as colours:
//!
//! ```css
//! .sidebar { background: #101418; }
//! .files .row:selected { background: var(--accent); color: black; }
//! ```
//!
//! A selector names parts of the window from the outside in ([`PARTS`]),
//! each with the states it must be in. Only that much of CSS is read: no
//! ids, elements, attributes or combinators but the space. The rules of
//! `themes/base.css`, which every theme starts from, give DHD its usual
//! look out of a theme's colours; a theme's own rules win over those.

use std::collections::HashMap;

use crate::Color;

/// What a rule can set on a part. `None` is "not said".
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Props {
    /// Fully transparent is no background at all.
    pub background: Option<Color>,
    /// The colour of text and of DHD's own icons. Passed down.
    pub color: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: Option<f32>,
    pub border_radius: Option<f32>,
    /// Passed down, as are the next two.
    pub font_size: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// The size is this part's own word, not one passed down to it.
    pub font_size_is_own: bool,
}

impl Props {
    /// Takes what `over` says, keeping the rest.
    fn overlay(&mut self, over: &Props) {
        self.background = over.background.or(self.background);
        self.color = over.color.or(self.color);
        self.border_color = over.border_color.or(self.border_color);
        self.border_width = over.border_width.or(self.border_width);
        self.border_radius = over.border_radius.or(self.border_radius);
        self.font_size = over.font_size.or(self.font_size);
        self.bold = over.bold.or(self.bold);
        self.italic = over.italic.or(self.italic);
    }

    /// Takes from the part this one is inside what passes down and is not
    /// said here.
    fn inherit(&mut self, outer: &Props) {
        self.color = self.color.or(outer.color);
        self.font_size = self.font_size.or(outer.font_size);
        self.bold = self.bold.or(outer.bold);
        self.italic = self.italic.or(outer.italic);
    }
}

/// A part of the window a theme can style.
#[derive(Debug, Clone, Copy)]
pub struct PartSpec {
    /// Its classes from the outside in: `["files", "row", "size"]`.
    pub path: &'static [&'static str],
    /// The states it can be in: `["hover", "selected"]`.
    pub states: &'static [&'static str],
    /// It has a background and a border to style; otherwise it is text or
    /// an icon, and only the colour and font properties do anything.
    pub boxed: bool,
}

const fn part(
    path: &'static [&'static str],
    states: &'static [&'static str],
    boxed: bool,
) -> PartSpec {
    PartSpec {
        path,
        states,
        boxed,
    }
}

/// Every part there is. `themes/base.css` says what each looks like.
pub const PARTS: &[PartSpec] = &[
    part(&["window"], &[], true),
    part(&["separator"], &[], true),
    part(&["header"], &[], true),
    part(&["header", "button"], &["hover"], true),
    part(&["header", "close"], &["hover"], true),
    part(&["header", "path"], &[], false),
    part(&["header", "path", "step"], &["hover", "current"], true),
    part(&["tabs"], &[], true),
    part(&["tabs", "tab"], &["active"], true),
    part(&["sidebar"], &[], true),
    part(&["sidebar", "heading"], &[], false),
    part(
        &["sidebar", "row"],
        &["hover", "active", "dimmed", "drop"],
        true,
    ),
    part(&["sidebar", "row", "icon"], &[], false),
    part(&["sidebar", "button"], &["hover"], true),
    part(&["files"], &["drop"], true),
    part(&["files", "title"], &["focused"], true),
    part(&["files", "heading"], &["sorted"], false),
    part(&["files", "note"], &[], false),
    part(
        &["files", "row"],
        &["hover", "selected", "unfocused", "marked", "folder", "drop"],
        true,
    ),
    part(&["files", "row", "number"], &[], false),
    part(&["files", "row", "icon"], &[], false),
    part(&["files", "row", "name"], &[], false),
    part(&["files", "row", "size"], &[], false),
    part(&["files", "row", "date"], &[], false),
    part(&["files", "row", "tag"], &[], false),
    part(&["files", "row", "match"], &[], true),
    part(&["parent"], &[], true),
    part(&["parent", "row"], &["hover", "current", "folder"], true),
    part(&["preview"], &[], true),
    part(&["preview", "title"], &["folder"], false),
    part(&["preview", "label"], &[], false),
    part(&["preview", "value"], &[], false),
    part(&["preview", "note"], &[], false),
    part(&["preview", "entry"], &["folder"], false),
    part(&["preview", "text"], &[], false),
    part(&["status"], &[], true),
    part(&["status", "message"], &["error"], false),
    part(&["status", "progress"], &[], false),
    part(&["status", "prompt"], &["danger"], false),
    part(&["status", "keys"], &[], false),
    part(&["status", "facts"], &[], false),
    part(&["pick"], &[], true),
    part(&["pick", "title"], &[], false),
    part(&["pick", "name"], &[], false),
    part(&["pick", "note"], &[], false),
    part(&["pick", "button"], &["hover", "primary"], true),
    part(&["menu"], &[], true),
    part(&["menu", "item"], &["hover", "active", "danger"], true),
    part(&["menu", "item", "key"], &[], false),
    part(&["picker"], &[], true),
    part(&["picker", "row"], &["hover", "selected"], true),
    part(&["picker", "row", "detail"], &[], false),
    part(&["picker", "row", "match"], &[], true),
    part(&["picker", "note"], &[], false),
    part(&["dialog"], &[], true),
    part(&["dialog", "title"], &[], false),
    part(&["dialog", "button"], &["hover", "primary"], true),
    part(&["dialog", "button", "key"], &[], false),
    part(&["dialog", "label"], &[], false),
    part(&["dialog", "switch"], &["hover", "on", "focused"], true),
    part(&["dialog", "old"], &[], false),
    part(&["dialog", "new"], &["unchanged", "problem"], false),
    part(&["dialog", "note"], &["problem"], false),
    part(&["hints"], &[], true),
    part(&["hints", "key"], &[], false),
    part(&["hints", "title"], &[], false),
    part(&["hints", "heading"], &[], false),
    part(&["jobs"], &[], true),
    part(&["jobs", "title"], &[], false),
    part(&["jobs", "note"], &[], false),
    part(&["jobs", "bar"], &[], true),
    part(&["jobs", "bar", "done"], &[], true),
    part(&["jobs", "button"], &["hover"], true),
];

/// The rules every theme starts from.
pub const BASE: &str = include_str!("../themes/base.css");

/// A class with the states asked of it: `.row:selected:unfocused`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Compound {
    class: String,
    states: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Rule {
    selector: Vec<Compound>,
    set: Props,
}

/// A part on the way to the one being asked about, with the states it is
/// in: `("row", &["selected", "folder"])`.
pub type Node<'a> = (&'a str, &'a [&'a str]);

/// A rule as a stylesheet has it, before it is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawRule {
    /// The selectors, commas and all.
    pub selectors: String,
    /// Where it is, for complaints: `mine.css:12`.
    pub at: String,
    /// Each declaration: the property, the value, where it is.
    pub declarations: Vec<(String, String, String)>,
}

/// The rules in force, in the order they apply.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// Later ones win.
    rules: Vec<Rule>,
    /// The rules that end in each class, by their place in `rules`.
    ending_in: HashMap<String, Vec<usize>>,
    /// What everything is inside.
    window: Props,
}

fn fits(compound: &Compound, node: &Node<'_>) -> bool {
    compound.class == node.0
        && compound
            .states
            .iter()
            .all(|state| node.1.contains(&state.as_str()))
}

/// Whether a selector picks out the last part of a path: its last class
/// is that part, and the ones before it are around it, in order.
fn matches(selector: &[Compound], path: &[Node<'_>]) -> bool {
    let (Some((last, before)), Some((leaf, mut around))) =
        (selector.split_last(), path.split_last())
    else {
        return false;
    };
    if !fits(last, leaf) {
        return false;
    }
    for compound in before.iter().rev() {
        loop {
            let Some((node, rest)) = around.split_last() else {
                return false;
            };
            around = rest;
            if fits(compound, node) {
                break;
            }
        }
    }
    true
}

impl Look {
    /// What the rules say about the part at the end of `path`, with what
    /// passes down from the parts around it.
    pub fn props(&self, path: &[Node<'_>]) -> Props {
        let mut props = Props::default();
        for end in (1..=path.len()).rev() {
            let at = &path[..end];
            let mut here = Props::default();
            if let Some(rules) = self.ending_in.get(at[end - 1].0) {
                for &index in rules {
                    let rule = &self.rules[index];
                    if matches(&rule.selector, at) {
                        here.overlay(&rule.set);
                    }
                }
            }
            if end == path.len() {
                props = here;
                props.font_size_is_own = here.font_size.is_some();
            } else {
                props.inherit(&here);
            }
        }
        if path.first().is_none_or(|first| first.0 != "window") {
            props.inherit(&self.window);
        }
        props
    }

    /// Makes the look out of the base rules and a theme's own. `var`
    /// gives what a custom property stands for. What is wrong with a
    /// theme's rule is added to `warnings`, and that rule or declaration
    /// left out.
    pub(crate) fn build(
        theme: &[RawRule],
        var: &dyn Fn(&str) -> Option<String>,
        warnings: &mut Vec<String>,
    ) -> Self {
        // (the theme's own, how particular, the order written) decides
        // which of two rules for one part wins.
        let mut ranked: Vec<((bool, usize, usize), Rule)> = Vec::new();
        let mut unheard = Vec::new();
        let sources = [(false, base_rules()), (true, theme.to_vec())];
        for (own, raw_rules) in sources {
            let warnings = if own { &mut *warnings } else { &mut unheard };
            for raw in raw_rules {
                let mut selectors = Vec::new();
                for text in raw.selectors.split(',') {
                    match selector(text.trim()) {
                        Ok(found) => selectors.push(found),
                        Err(problem) => warnings.push(format!("{}: {problem}", raw.at)),
                    }
                }
                let mut set = Props::default();
                for (property, value, at) in &raw.declarations {
                    match declare(&mut set, property, value, var) {
                        Ok(boxed_only) => {
                            // Said of parts that have no box to show it on.
                            if boxed_only
                                && !selectors.is_empty()
                                && selectors.iter().all(|found| !reaches_a_box(found))
                            {
                                warnings.push(format!(
                                    "{at}: {property} does nothing on {}: it is text",
                                    raw.selectors.trim()
                                ));
                            }
                        }
                        Err(problem) => warnings.push(format!("{at}: {problem}")),
                    }
                }
                if set == Props::default() {
                    continue;
                }
                for found in selectors {
                    let weight = found.iter().map(|c| 1 + c.states.len()).sum();
                    ranked.push((
                        (own, weight, ranked.len()),
                        Rule {
                            selector: found,
                            set,
                        },
                    ));
                }
            }
        }
        debug_assert!(unheard.is_empty(), "base.css: {unheard:?}");
        ranked.sort_by_key(|(rank, _)| *rank);

        let mut look = Look::default();
        for (_, rule) in ranked {
            let class = rule
                .selector
                .last()
                .expect("a selector has a class")
                .class
                .clone();
            look.ending_in
                .entry(class)
                .or_default()
                .push(look.rules.len());
            look.rules.push(rule);
        }
        look.window = look.props(&[("window", &[])]);
        look
    }
}

/// The rules of `base.css`.
fn base_rules() -> Vec<RawRule> {
    crate::themes::rules_of(BASE, "base.css")
}

/// Reads one selector and checks it against the parts there are.
fn selector(text: &str) -> Result<Vec<Compound>, String> {
    if text.is_empty() {
        return Err("a rule has no selector".to_string());
    }
    let mut found = Vec::new();
    for word in text.split_whitespace() {
        // `:root` is the whole window.
        let word = if word == ":root" { ".window" } else { word };
        let Some(rest) = word.strip_prefix('.') else {
            return Err(format!(
                "{text}: {word} is not a part. Parts are written .name, such as .sidebar"
            ));
        };
        let mut pieces = rest.split(':');
        let class = pieces.next().unwrap_or_default().to_string();
        let states: Vec<String> = pieces.map(str::to_string).collect();
        let known: Vec<&PartSpec> = PARTS
            .iter()
            .filter(|part| part.path.last() == Some(&class.as_str()))
            .collect();
        if known.is_empty() {
            let mut names: Vec<&str> = PARTS
                .iter()
                .filter_map(|part| part.path.last().copied())
                .collect();
            names.sort_unstable();
            names.dedup();
            return Err(format!(
                "{text}: there is no part called .{class}. There are: {}",
                names.join(", ")
            ));
        }
        for state in &states {
            if !known
                .iter()
                .any(|part| part.states.contains(&state.as_str()))
            {
                let mut states: Vec<&str> = known
                    .iter()
                    .flat_map(|part| part.states.iter().copied())
                    .collect();
                states.sort_unstable();
                states.dedup();
                return Err(if states.is_empty() {
                    format!("{text}: .{class} has no states, so no :{state}")
                } else {
                    format!(
                        "{text}: .{class} has no state :{state}. It has: {}",
                        states.join(", ")
                    )
                });
            }
        }
        found.push(Compound { class, states });
    }
    if reached(&found).next().is_none() {
        return Err(format!(
            "{text}: nothing in the window is laid out like that"
        ));
    }
    Ok(found)
}

/// The parts a selector can pick out, each taken in every state at once.
fn reached(selector: &[Compound]) -> impl Iterator<Item = &'static PartSpec> + '_ {
    PARTS.iter().filter(move |part| {
        let nodes: Vec<Node<'_>> = (1..=part.path.len())
            .map(|end| {
                let states = PARTS
                    .iter()
                    .find(|known| known.path == &part.path[..end])
                    .map_or(&[][..], |known| known.states);
                (part.path[end - 1], states)
            })
            .collect();
        matches(selector, &nodes)
    })
}

fn reaches_a_box(selector: &[Compound]) -> bool {
    reached(selector).any(|part| part.boxed)
}

/// Sets what one declaration says. Gives back whether the property is one
/// only a box can show.
fn declare(
    set: &mut Props,
    property: &str,
    value: &str,
    var: &dyn Fn(&str) -> Option<String>,
) -> Result<bool, String> {
    let value = expand(value, var, 0)
        .ok_or_else(|| format!("{property}: {value:?} uses a property that is not defined"))?;
    let value = value.trim();
    let a_color = || color(value).ok_or_else(|| format!("{property}: {value:?} is not a colour"));
    let a_length = || {
        length(value)
            .ok_or_else(|| format!("{property}: expected a size such as 4px, found {value:?}"))
    };
    match property {
        "background" | "background-color" => set.background = Some(a_color()?),
        "color" => {
            set.color = Some(a_color()?);
            return Ok(false);
        }
        "border-color" => set.border_color = Some(a_color()?),
        "border-width" => set.border_width = Some(a_length()?),
        "border-radius" => set.border_radius = Some(a_length()?),
        // A width, a colour and a style that is taken as read, in any
        // order: `1px solid #333`. `none` is no border.
        "border" => {
            if value == "none" {
                set.border_width = Some(0.0);
                return Ok(true);
            }
            for word in words(value) {
                if let Some(width) = length(word) {
                    set.border_width = Some(width);
                } else if let Some(found) = color(word) {
                    set.border_color = Some(found);
                } else if word != "solid" {
                    return Err(format!("border: {word:?} is not a width or a colour"));
                }
            }
        }
        "font-size" => {
            let size = a_length()?;
            if !(6.0..=48.0).contains(&size) {
                return Err(format!("font-size: {value} is not between 6px and 48px"));
            }
            set.font_size = Some(size);
            return Ok(false);
        }
        "font-weight" => {
            set.bold = Some(match value {
                "normal" => false,
                "bold" | "bolder" => true,
                other => match other.parse::<u16>() {
                    Ok(weight) => weight >= 600,
                    Err(_) => {
                        return Err(format!(
                            "font-weight: expected normal or bold, found {value:?}"
                        ));
                    }
                },
            });
            return Ok(false);
        }
        "font-style" => {
            set.italic = Some(match value {
                "normal" => false,
                "italic" | "oblique" => true,
                _ => {
                    return Err(format!(
                        "font-style: expected normal or italic, found {value:?}"
                    ));
                }
            });
            return Ok(false);
        }
        _ => {
            return Err(format!(
                "{property} is not something a rule can set. There is: background, color, \
                 border, border-color, border-width, border-radius, font-size, font-weight, \
                 font-style"
            ));
        }
    }
    Ok(true)
}

/// The words of a value, with what is in brackets kept together.
fn words(value: &str) -> Vec<&str> {
    split(value, char::is_whitespace)
}

/// Splits where `at` says, but not inside brackets.
fn split(value: &str, at: impl Fn(char) -> bool) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    for (index, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if depth == 0 && at(c) => {
                pieces.push(&value[start..index]);
                start = index + c.len_utf8();
            }
            _ => {}
        }
    }
    pieces.push(&value[start..]);
    pieces
        .into_iter()
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
        .collect()
}

/// Puts what each `var(--name)` stands for in its place.
fn expand(value: &str, var: &dyn Fn(&str) -> Option<String>, depth: u8) -> Option<String> {
    let Some(start) = value.find("var(") else {
        return Some(value.to_string());
    };
    if depth > 8 {
        return None;
    }
    // The bracket that closes this one.
    let mut open = 0usize;
    let end = value[start..].char_indices().find_map(|(index, c)| {
        match c {
            '(' => open += 1,
            ')' => {
                open -= 1;
                if open == 0 {
                    return Some(start + index);
                }
            }
            _ => {}
        }
        None
    })?;
    let inside = &value[start + 4..end];
    let (name, fallback) = match inside.split_once(',') {
        Some((name, fallback)) => (name, Some(fallback)),
        None => (inside, None),
    };
    let stands_for = match var(name.trim().strip_prefix("--")?) {
        Some(found) => found,
        None => fallback?.trim().to_string(),
    };
    let stands_for = expand(&stands_for, var, depth + 1)?;
    expand(
        &format!("{}{stands_for}{}", &value[..start], &value[end + 1..]),
        var,
        depth + 1,
    )
}

fn length(value: &str) -> Option<f32> {
    value
        .strip_suffix("px")
        .unwrap_or(value)
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|length| length.is_finite() && *length >= 0.0)
}

/// A colour as a rule may write it: what a theme's colours may be, and
/// `transparent`, and a mix of two.
fn color(value: &str) -> Option<Color> {
    let value = value.trim();
    if value == "transparent" || value == "none" {
        return Some(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        });
    }
    let Some(inside) = value
        .strip_prefix("color-mix(")
        .and_then(|rest| rest.strip_suffix(')'))
    else {
        return crate::themes::css_color(value);
    };
    // `in srgb, <colour> [<percent>], <colour> [<percent>]`
    let pieces = split(inside, |c| c == ',');
    let [space, first, second] = pieces.as_slice() else {
        return None;
    };
    if !space.starts_with("in ") {
        return None;
    }
    let share = |piece: &str| -> Option<(Color, Option<f32>)> {
        let mut found = None;
        let mut percent = None;
        for word in words(piece) {
            match word.strip_suffix('%') {
                Some(number) => percent = Some(number.trim().parse::<f32>().ok()? / 100.0),
                None => found = Some(color(word)?),
            }
        }
        Some((found?, percent))
    };
    let ((a, a_share), (b, b_share)) = (share(first)?, share(second)?);
    let (a_share, b_share) = match (a_share, b_share) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => (a, 1.0 - a),
        (None, Some(b)) => (1.0 - b, b),
        (None, None) => (0.5, 0.5),
    };
    let total = a_share + b_share;
    if total <= 0.0 || a_share < 0.0 || b_share < 0.0 {
        return None;
    }
    let (a_share, b_share) = (a_share / total, b_share / total);
    // Mixed by how much of each is there, so that a mix with nothing
    // (transparent) only thins the colour.
    let (a_alpha, b_alpha) = (f32::from(a.a) / 255.0, f32::from(b.a) / 255.0);
    let alpha = a_alpha * a_share + b_alpha * b_share;
    let channel = |a: u8, b: u8| {
        if alpha <= 0.0 {
            return 0;
        }
        ((f32::from(a) * a_alpha * a_share + f32::from(b) * b_alpha * b_share) / alpha)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Some(Color {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(css: &str) -> (Look, Vec<String>) {
        let colors = |name: &str| {
            Some(
                match name {
                    "background" => "#101010",
                    "surface" => "#202020",
                    "text" => "#f0f0f0",
                    "muted" => "#808080",
                    "accent" => "#00ff00",
                    "selection" => "#303060",
                    "marked" => "#ffff00",
                    "search" => "#604000",
                    "border" => "#404040",
                    "danger" => "#ff0000",
                    "popup" => "#282828",
                    "radius" => "7px",
                    "mine" => "var(--accent)",
                    _ => return None,
                }
                .to_string(),
            )
        };
        let mut warnings = Vec::new();
        let rules = crate::themes::rules_of(css, "t.css");
        (Look::build(&rules, &colors, &mut warnings), warnings)
    }

    fn hex(color: Option<Color>) -> String {
        color.map_or_else(|| "none".to_string(), |c| c.to_string())
    }

    #[test]
    fn the_base_rules_give_the_usual_look() {
        let (look, warnings) = look("");
        assert_eq!(warnings, [] as [String; 0]);

        let window = look.props(&[("window", &[])]);
        assert_eq!(hex(window.background), "#101010");
        assert_eq!(hex(window.color), "#f0f0f0");
        assert_eq!(hex(look.props(&[("sidebar", &[])]).background), "#202020");

        // A row has no background until it is in a state that gives one,
        // and the later, or the more particular, of two states wins.
        let row = |states: &[&str]| look.props(&[("files", &[]), ("row", states)]);
        assert_eq!(row(&[]).background, None);
        assert_eq!(row(&[]).border_radius, Some(7.0));
        assert_eq!(hex(row(&["selected"]).background), "#303060");
        assert_eq!(hex(row(&["hover", "selected"]).background), "#303060");
        assert_eq!(hex(row(&["selected", "unfocused"]).background), "#404040");
        // 45% of the way from the background to the selection.
        assert_eq!(hex(row(&["hover"]).background), "#1e1e34");

        // Colour passes down: a name takes its row's, a size has its own,
        // and what says nothing takes the window's.
        let inside = |states: &[&str], part: &str| {
            hex(look
                .props(&[("files", &[]), ("row", states), (part, &[])])
                .color)
        };
        assert_eq!(inside(&[], "name"), "#f0f0f0");
        assert_eq!(inside(&["marked"], "name"), "#ffff00");
        assert_eq!(inside(&["marked"], "size"), "#808080");
        assert_eq!(inside(&[], "icon"), "#808080");
        assert_eq!(inside(&["folder"], "icon"), "#00ff00");
        assert_eq!(inside(&["folder", "marked"], "icon"), "#ffff00");

        // Mixed with nothing, a colour is only thinned.
        let close = look.props(&[("header", &[]), ("close", &["hover"])]);
        assert_eq!(hex(close.background), "#ff0000d9");
        let button = look.props(&[("pick", &[]), ("button", &["primary"])]);
        assert_eq!(button.border_width, Some(1.0));
        assert_eq!(hex(button.border_color), "#00ff00");
        assert_eq!(button.border_radius, Some(4.0));
    }

    #[test]
    fn a_themes_rules_win_over_the_base_ones() {
        let (look, warnings) = look(
            ".row:hover { background: #111111 }\n\
             .files .row:selected { background: var(--mine); color: black; border-radius: 0 }\n\
             .sidebar, .preview { background: rgb(1, 2, 3); border: 2px solid var(--accent) }\n\
             .files .row:folder { font-weight: bold; font-style: italic }\n\
             :root { font-size: 15px }\n\
             .status { font-size: 12px; background: transparent }\n\
             .tabs .tab:active { background: color-mix(in srgb, var(--accent), black) }\n",
        );
        assert_eq!(warnings, [] as [String; 0]);

        // Less particular than the base rule it is up against, and it
        // still wins: it is the theme's.
        let row = |states: &[&str]| look.props(&[("files", &[]), ("row", states)]);
        assert_eq!(hex(row(&["hover"]).background), "#111111");
        assert_eq!(hex(row(&["selected"]).background), "#00ff00");
        assert_eq!(hex(row(&["selected"]).color), "#000000");
        assert_eq!(row(&["selected"]).border_radius, Some(0.0));
        // Among the theme's own, the more particular wins.
        assert_eq!(hex(row(&["hover", "selected"]).background), "#00ff00");
        assert_eq!(
            hex(look
                .props(&[("picker", &[]), ("row", &["hover"])])
                .background),
            "#111111"
        );

        let sidebar = look.props(&[("sidebar", &[])]);
        assert_eq!(hex(sidebar.background), "#010203");
        assert_eq!(
            (sidebar.border_width, hex(sidebar.border_color)),
            (Some(2.0), "#00ff00".into())
        );

        // Fonts pass down, and a part's own word wins over what passes.
        let name = look.props(&[("files", &[]), ("row", &["folder"]), ("name", &[])]);
        assert_eq!(
            (name.bold, name.italic, name.font_size),
            (Some(true), Some(true), Some(15.0))
        );
        assert!(!name.font_size_is_own, "passed down from the window");
        assert!(look.props(&[("status", &[])]).font_size_is_own);
        let facts = look.props(&[("status", &[]), ("facts", &[])]);
        assert_eq!(facts.font_size, Some(12.0));
        assert_eq!(
            look.props(&[("status", &[])]).background.map(|c| c.a),
            Some(0)
        );
        let tab = look.props(&[("tabs", &[]), ("tab", &["active"])]);
        assert_eq!(hex(tab.background), "#008000");
    }

    #[test]
    fn what_is_wrong_with_a_rule_is_said_and_the_rest_still_applies() {
        let (look, warnings) = look(
            ".sidbar { background: red }\n\
             .files .row:chosen { color: #fff }\n\
             .sidebar .size { color: #fff }\n\
             #main, div { color: #fff }\n\
             .tabs { colour: #fff; background: #123456; padding: 4px }\n\
             .header { background: nearly-blue; border-radius: wide }\n\
             .files .heading { background: #000; color: var(--nothing) }\n\
             .status .facts { border: 1px dotted #000 }\n\
             .hints { color: var(--nothing, #abcdef) }\n",
        );
        let said = |part: &str| {
            assert!(
                warnings.iter().any(|warning| warning.contains(part)),
                "{part:?} not in {warnings:#?}"
            );
        };
        said("t.css:1: .sidbar: there is no part called .sidbar. There are: bar, button, close");
        said("t.css:2: .files .row:chosen: .row has no state :chosen. It has: active, current");
        said("t.css:3: .sidebar .size: nothing in the window is laid out like that");
        said("t.css:4: #main: #main is not a part");
        said("t.css:4: div: div is not a part");
        said("t.css:5: colour is not something a rule can set");
        said("t.css:5: padding is not something a rule can set");
        said("t.css:6: background: \"nearly-blue\" is not a colour");
        said("t.css:6: border-radius: expected a size such as 4px, found \"wide\"");
        said("t.css:7: background does nothing on .files .heading: it is text");
        said("t.css:7: color: \"var(--nothing)\" uses a property that is not defined");
        said("t.css:8: border: \"dotted\" is not a width or a colour");
        assert_eq!(warnings.len(), 12, "{warnings:#?}");

        // What was right in a rule with something wrong still holds.
        assert_eq!(hex(look.props(&[("tabs", &[])]).background), "#123456");
        assert_eq!(hex(look.props(&[("hints", &[])]).color), "#abcdef");
    }

    #[test]
    fn every_part_can_be_reached_and_the_base_rules_are_sound() {
        let mut unheard = Vec::new();
        let var = |name: &str| Some(if name == "radius" { "7px" } else { "#000000" }.to_string());
        Look::build(&[], &var, &mut unheard);
        for part in PARTS {
            let text = part
                .path
                .iter()
                .map(|class| format!(".{class}"))
                .collect::<Vec<_>>()
                .join(" ");
            assert!(selector(&text).is_ok(), "{text}");
            for state in part.states {
                assert!(
                    selector(&format!("{text}:{state}")).is_ok(),
                    "{text}:{state}"
                );
            }
        }
    }
}
