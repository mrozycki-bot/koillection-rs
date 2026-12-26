//! Checks the colours of `styles/tokens.css` after WCAG 2.2 AA.

use std::collections::HashMap;

const TOKENS: &str = include_str!("../../styles/tokens.css");

/// Text or mark, what it stands on, and the contrast that it needs.
const PAIRS: [(&str, &str, f64); 28] = [
    ("ink", "bg", 4.5),
    ("ink", "raised", 4.5),
    ("ink", "soft", 4.5),
    ("ink", "tint", 4.5),
    ("mute", "bg", 4.5),
    ("mute", "raised", 4.5),
    ("mute", "soft", 4.5),
    ("accent", "bg", 4.5),
    ("accent", "soft", 4.5),
    ("accent", "raised", 4.5),
    ("accent-hover", "tint", 4.5),
    ("on-accent", "accent", 4.5),
    ("on-accent", "accent-hover", 4.5),
    ("coral", "bg", 4.5),
    ("danger", "bg", 4.5),
    ("danger", "raised", 4.5),
    ("danger", "danger-soft", 4.5),
    ("on-danger", "danger", 4.5),
    ("warn", "bg", 4.5),
    ("warn", "warn-soft", 4.5),
    ("warn", "tint", 4.5),
    ("ink", "warn-soft", 4.5),
    ("ink", "danger-soft", 4.5),
    ("on-nav", "nav", 4.5),
    ("on-nav", "nav-on", 4.5),
    ("field", "bg", 3.0),
    ("field", "raised", 3.0),
    ("star", "bg", 3.0),
];

type Tokens = HashMap<&'static str, &'static str>;

/// The tokens of the first rule that starts with `selector`.
fn tokens(selector: &str) -> Tokens {
    let start = TOKENS.find(selector).expect("the rule") + selector.len();
    let rule = &TOKENS[start..];
    rule[..rule.find('}').expect("the end of the rule")]
        .split(';')
        .filter_map(|line| line.rsplit_once("--").map(|_| line))
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.rsplit_once("--")?.1, value.trim()))
        })
        .collect()
}

fn light() -> Tokens {
    tokens("\n:root {")
}

fn dark() -> Tokens {
    let mut all = light();
    all.extend(tokens(
        "\n:root:where([data-theme=\"dark\"], .theme-dark) {",
    ));
    all
}

fn colour(tokens: &Tokens, name: &str) -> [f64; 3] {
    let value = tokens[name];
    if let Some(other) = value.strip_prefix("var(--") {
        return colour(tokens, other.trim_end_matches(')'));
    }
    let hex = value.strip_prefix('#').expect("a colour like #00796b");
    [0, 2, 4].map(|i| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).expect("two hex digits")))
}

fn luminance(colour: [f64; 3]) -> f64 {
    let [r, g, b] = colour.map(|value| {
        let value = value / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(tokens: &Tokens, a: &str, b: &str) -> f64 {
    let (a, b) = (luminance(colour(tokens, a)), luminance(colour(tokens, b)));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn black_on_white_has_the_highest_contrast() {
    let tokens = HashMap::from([("a", "#000000"), ("b", "#ffffff"), ("c", "var(--b)")]);
    assert!((contrast(&tokens, "a", "c") - 21.0).abs() < 0.001);
}

#[test]
fn colours_have_enough_contrast_in_both_themes() {
    for (theme, tokens) in [("light", light()), ("dark", dark())] {
        for (text, ground, needed) in PAIRS {
            let ratio = contrast(&tokens, text, ground);
            assert!(
                ratio >= needed,
                "{theme}: {text} on {ground} has {ratio:.2} instead of {needed}"
            );
        }
    }
}

#[test]
fn the_themes_differ() {
    assert_ne!(light()["bg"], dark()["bg"]);
}
