//! The markup of the published website. Every text entered by users goes through `esc`.

use std::fmt::Write;

use chrono::{DateTime, Utc};
use koillection_shared::shown_list_entries;

use crate::services::github_pages::page_time::time_element;
use crate::services::github_pages::site_builder::{AssetCopier, ExportDatum, ExportTag};

pub const STATIC_CSS: &str = include_str!("site/style.css");
pub const STATIC_JS: &str = include_str!("site/app.js");

/// The fonts of the web app with their licences, as the site must not load anything from elsewhere.
/// The names are those below `assets/fonts/`.
pub const FONTS: [(&str, &[u8]); 4] = [
    (
        "cooper-hewitt-bold.woff2",
        include_bytes!("../../../../web/fonts/cooper-hewitt-bold.woff2"),
    ),
    (
        "cooper-hewitt-OFL.txt",
        include_bytes!("../../../../web/fonts/cooper-hewitt-OFL.txt"),
    ),
    (
        "figtree.woff2",
        include_bytes!("../../../../web/fonts/figtree.woff2"),
    ),
    (
        "figtree-OFL.txt",
        include_bytes!("../../../../web/fonts/figtree-OFL.txt"),
    ),
];

const LOGO: &str = "<svg viewBox=\"0 0 48 48\" aria-hidden=\"true\">\
    <path fill=\"#fff\" d=\"M8 40c-3-9 3-13 8-16C24 19 26 14 25 6c9 3 14 12 10 21-3 8-10 11-17 \
    10-4-1-7 1-10 3z\"/>\
    <path fill=\"#ff7a6b\" d=\"M27 8c6 3 9 9 8 15-5 1-9-3-8-15zM17 25c5-1 8 2 7 7-5 2-9-1-7-7z\"/>\
    <circle cx=\"29\" cy=\"12\" r=\"1.6\" fill=\"#1d2524\"/></svg>";

const SEARCH_ICON: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" fill=\"none\" \
    stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\">\
    <circle cx=\"11\" cy=\"11\" r=\"6.5\"/><path d=\"m16 16 4.5 4.5\"/></svg>";

/// A kind of entries with an overview of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Collections,
    Wishlists,
    Albums,
}

impl Section {
    /// The folder of its pages.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Wishlists => "wishlists",
            Self::Albums => "albums",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Collections => "Collections",
            Self::Wishlists => "Wishlists",
            Self::Albums => "Albums",
        }
    }
}

/// What all pages of a site show.
pub struct Frame<'a> {
    pub site_title: &'a str,
    /// The sections with entries.
    pub sections: Vec<Section>,
    pub interactive_js: bool,
    pub generated_at: DateTime<Utc>,
}

pub struct Page<'a> {
    pub title: &'a str,
    /// The way from the page to the root of the site, such as `../../`.
    pub root: &'a str,
    pub section: Option<Section>,
    /// Whether it lists all entries of its section.
    pub is_overview: bool,
    /// The entries above the page within its section: address from the root, and name.
    pub above: Vec<(String, &'a str)>,
    pub body: String,
}

impl Frame<'_> {
    pub fn render(&self, page: &Page<'_>) -> String {
        let root = page.root;
        let site_title = esc(self.site_title);
        let full_title = if page.title == self.site_title {
            site_title.clone()
        } else {
            format!("{} — {site_title}", esc(page.title))
        };
        let links: String = self
            .sections
            .iter()
            .map(|section| {
                let current = match page.section {
                    Some(current) if current == *section && page.is_overview => {
                        " aria-current=\"page\""
                    }
                    Some(current) if current == *section => " aria-current=\"true\"",
                    _ => "",
                };
                format!(
                    "<a href=\"{root}{}/index.html\"{current}>{}</a>",
                    section.folder(),
                    section.title()
                )
            })
            .collect();
        // Shown by the script, as it does nothing without it
        let search = if self.interactive_js {
            format!(
                "<label class=\"search\" data-with-js hidden>{SEARCH_ICON}\
                 <span class=\"sr\">Search</span>\
                 <input type=\"search\" id=\"search\" placeholder=\"Search\" role=\"combobox\" \
                 aria-expanded=\"false\" aria-controls=\"found\" aria-autocomplete=\"list\" \
                 autocomplete=\"off\" data-root=\"{root}\"></label>\
                 <div class=\"found\" id=\"found\" hidden></div>"
            )
        } else {
            String::new()
        };
        let script = if self.interactive_js {
            format!("<script src=\"{root}assets/app.js\" defer></script>\n")
        } else {
            String::new()
        };
        let crumbs = if page.section.is_some() {
            self.render_crumbs(page)
        } else {
            String::new()
        };
        format!(
            "<!DOCTYPE html>\n\
             <html lang=\"en\">\n\
             <head>\n\
             <meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <title>{full_title}</title>\n\
             <link rel=\"stylesheet\" href=\"{root}assets/style.css\">\n\
             {script}\
             </head>\n\
             <body>\n\
             <a class=\"skip\" href=\"#content\">Skip to content</a>\n\
             <header class=\"bar\"><div>\n\
             <a class=\"brand\" href=\"{root}index.html\">{LOGO}<span>{site_title}</span></a>\n\
             <nav aria-label=\"Pages\">{links}</nav>\n\
             {search}\
             </div></header>\n\
             <main id=\"content\" tabindex=\"-1\">{crumbs}{}</main>\n\
             <footer>Generated by Koillection on {}</footer>\n\
             </body>\n\
             </html>\n",
            page.body,
            time_element(self.generated_at)
        )
    }

    fn render_crumbs(&self, page: &Page<'_>) -> String {
        let root = page.root;
        let mut links = format!("<li><a href=\"{root}index.html\">Home</a></li>");
        if let Some(section) = page.section.filter(|_| !page.is_overview) {
            // Without a page of its own if it has no entries
            if self.sections.contains(&section) {
                let _ = write!(
                    links,
                    "<li><a href=\"{root}{}/index.html\">{}</a></li>",
                    section.folder(),
                    section.title()
                );
            }
        }
        for (path, name) in &page.above {
            let _ = write!(links, "<li><a href=\"{root}{path}\">{}</a></li>", esc(name));
        }
        format!(
            "<nav aria-label=\"Breadcrumb\"><ol class=\"crumbs\">{links}\
             <li aria-current=\"page\">{}</li></ol></nav>",
            esc(page.title)
        )
    }
}

/// A link to an entry, with its picture.
pub struct Card<'a> {
    /// From the root of the site.
    pub path: String,
    pub name: &'a str,
    /// What the first letter stands on if there is no image.
    pub color: Option<&'a str>,
    pub image: Option<&'a str>,
    pub details: Vec<String>,
    /// The labels for the filter.
    pub tags: Vec<&'a str>,
}

impl Card<'_> {
    fn render(&self, root: &str, with_tags: bool) -> String {
        let tags = if with_tags {
            let labels = serde_json::Value::from(self.tags.clone());
            format!(" data-tags=\"{}\"", esc(&labels.to_string()))
        } else {
            String::new()
        };
        let details: String = self
            .details
            .iter()
            .map(|detail| format!("<small>{}</small>", esc(detail)))
            .collect();
        format!(
            "<li{tags}><a href=\"{root}{}\">{}<b>{}</b>{details}</a></li>",
            self.path,
            render_cover(root, self.image, self.name, self.color),
            esc(self.name)
        )
    }
}

/// Collections, wishlists or albums.
pub fn render_round_grid<'a>(cards: impl IntoIterator<Item = &'a Card<'a>>, root: &str) -> String {
    let cards: String = cards
        .into_iter()
        .map(|card| card.render(root, false))
        .collect();
    format!("<ul class=\"rounds\">{cards}</ul>")
}

pub fn render_item_grid<'a>(
    cards: impl IntoIterator<Item = &'a Card<'a>>,
    root: &str,
    with_tags: bool,
) -> String {
    let cards: String = cards
        .into_iter()
        .map(|card| card.render(root, with_tags))
        .collect();
    format!("<ul class=\"items\">{cards}</ul>")
}

pub fn render_cover(root: &str, image: Option<&str>, name: &str, color: Option<&str>) -> String {
    if let Some(image) = image {
        return format!(
            "<span class=\"cv\"><img src=\"{root}{}\" alt=\"\" loading=\"lazy\"></span>",
            esc(image)
        );
    }
    let letter: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    let style = color
        .and_then(safe_color)
        .map(|color| format!(" style=\"background:{color}\""))
        .unwrap_or_default();
    format!(
        "<span class=\"cv\"><span class=\"none\"{style} data-letter=\"{}\"></span></span>",
        esc(&letter)
    )
}

/// The buttons that show only the items with a tag.
pub fn render_filter(labels: &[&str]) -> String {
    let buttons: String = labels
        .iter()
        .map(|label| {
            let label = esc(label);
            format!(
                "<button type=\"button\" class=\"chip\" aria-pressed=\"false\" \
                 data-tag=\"{label}\">{label}</button>"
            )
        })
        .collect();
    format!(
        "<div class=\"chips filter\" role=\"group\" aria-label=\"Show items with the tag\" \
         data-filter data-with-js hidden>\
         <button type=\"button\" class=\"chip\" aria-pressed=\"true\">All</button>{buttons}</div>"
    )
}

/// A part of a page with a heading, and next to it a link given as address and text.
pub fn render_section(title: &str, link: Option<(&str, &str)>, content: &str) -> String {
    let link = link
        .map(|(address, text)| format!("<a href=\"{address}\">{text}</a>"))
        .unwrap_or_default();
    format!("<section><div class=\"sh\"><h2>{title}</h2>{link}</div>{content}</section>")
}

pub fn render_nothing(text: &str) -> String {
    format!("<p class=\"nothing\">{text}</p>")
}

/// The title of a page with facts below it. `cover` can be empty.
pub fn render_head(cover: &str, title: &str, facts: &[String]) -> String {
    format!(
        "<div class=\"head\">{cover}<div><h1>{}</h1>{}</div></div>",
        esc(title),
        render_facts(facts)
    )
}

pub fn render_facts(facts: &[String]) -> String {
    if facts.is_empty() {
        return String::new();
    }
    let facts: String = facts
        .iter()
        .map(|fact| format!("<span>{}</span> ", esc(fact)))
        .collect();
    format!("<p class=\"facts\">{}</p>", facts.trim_end())
}

pub fn render_tags(tags: &[ExportTag]) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let chips: String = tags
        .iter()
        .map(|tag| {
            let dot = tag
                .color
                .as_deref()
                .and_then(safe_color)
                .map(|color| format!("<i style=\"background:{color}\"></i>"))
                .unwrap_or_default();
            format!("<li class=\"chip\">{dot}{}</li>", esc(&tag.label))
        })
        .collect();
    format!("<ul class=\"chips\" aria-label=\"Tags\">{chips}</ul>")
}

/// A picture that the viewer of the script shows. Without the script, the link opens the file.
pub struct Enlargeable<'a> {
    pub class: &'a str,
    pub root: &'a str,
    pub file: &'a str,
    pub title: &'a str,
    /// Shown below the enlarged picture.
    pub about: &'a str,
}

impl Enlargeable<'_> {
    pub fn render(&self, content: &str) -> String {
        let about = if self.about.is_empty() {
            String::new()
        } else {
            format!(" data-about=\"{}\"", esc(self.about))
        };
        let title = esc(self.title);
        format!(
            "<a class=\"{}\" href=\"{}{}\" data-view data-title=\"{title}\"{about}>{content}</a>",
            self.class,
            self.root,
            esc(self.file)
        )
    }
}

/// `count` with its noun, such as "1 item" or "2,052 items".
pub fn count_of(count: usize, one: &str, many: &str) -> String {
    let digits = count.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{grouped} {}", if count == 1 { one } else { many })
}

pub fn render_fields(data: &[ExportDatum], root: &str, assets: &mut AssetCopier<'_>) -> String {
    if data.is_empty() {
        return String::new();
    }
    let rows: String = data
        .iter()
        .map(|datum| {
            let label = datum.label.as_deref().unwrap_or(&datum.datum_type);
            format!(
                "<div><dt>{}</dt><dd>{}</dd></div>",
                esc(label),
                render_value(datum, label, root, assets)
            )
        })
        .collect();
    format!("<dl class=\"fields\">{rows}</dl>")
}

fn render_value(
    datum: &ExportDatum,
    label: &str,
    root: &str,
    assets: &mut AssetCopier<'_>,
) -> String {
    let value = datum.value.as_deref().unwrap_or("");
    match datum.datum_type.as_str() {
        kind @ ("image" | "sign") => {
            let paths = [
                datum.image.as_deref(),
                datum.image_large_thumbnail.as_deref(),
                datum.image_small_thumbnail.as_deref(),
            ];
            let (thumb, full) = assets.copy_image_pair(paths[0], paths[1], paths[2], label);
            let Some(thumb) = thumb.as_deref().or(full.as_deref()) else {
                return assets.skipped_note(&paths);
            };
            let picture = Enlargeable {
                class: if kind == "sign" {
                    "thumb sign"
                } else {
                    "thumb"
                },
                root,
                file: full.as_deref().unwrap_or(thumb),
                title: label,
                about: "",
            };
            picture.render(&format!(
                "<img src=\"{root}{}\" alt=\"{}\" loading=\"lazy\">",
                esc(thumb),
                esc(label)
            ))
        }
        "file" => {
            let Some(file) = datum.file.as_deref() else {
                return String::new();
            };
            let owner = datum.original_filename.as_deref().unwrap_or(label);
            let Some(path) = assets.copy_path(file, owner) else {
                return assets.skipped_note(&[Some(file)]);
            };
            let name = datum
                .original_filename
                .as_deref()
                .unwrap_or("Download file");
            format!(
                "<a href=\"{root}{}\" download>{}</a>",
                esc(&path),
                esc(name)
            )
        }
        "video" => {
            let Some(video) = datum.video.as_deref() else {
                return String::new();
            };
            let Some(path) = assets.copy_video(video, label) else {
                return assets.skipped_note(&[Some(video)]);
            };
            format!(
                "<video class=\"datum-video\" src=\"{root}{}\" controls preload=\"metadata\">\
                 </video>",
                esc(&path)
            )
        }
        "link" => {
            let address = value.trim();
            if is_web_address(address) {
                format!(
                    "<a href=\"{0}\" target=\"_blank\" rel=\"noopener noreferrer\">{0}</a>",
                    esc(address)
                )
            } else {
                esc(address)
            }
        }
        "price" => {
            let currency = datum.currency.as_deref().unwrap_or("");
            format!("<b>{} {}</b>", esc(value), esc(currency))
        }
        "checkbox" => {
            let checked = matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes");
            (if checked { "Yes" } else { "No" }).to_string()
        }
        "rating" => match value.trim().parse::<u8>() {
            Ok(score @ 0..=10) => format!(
                "<span class=\"stars\" style=\"--score:{score}\" aria-hidden=\"true\"></span>\
                 {score} / 10"
            ),
            _ if value.is_empty() => "0 / 10".to_string(),
            _ => format!("{} / 10", esc(value)),
        },
        "list" | "choice-list" => render_list(value),
        _ => esc_lines(value),
    }
}

/// Several entries as a list and a single one as plain text, like Legacy PHP.
pub fn render_list(value: &str) -> String {
    let entries = shown_list_entries(value);
    match entries.as_slice() {
        [] => String::new(),
        [entry] => esc_lines(entry),
        _ => {
            let entries: String = entries
                .iter()
                .map(|entry| format!("<li>{}</li>", esc_lines(entry)))
                .collect();
            format!("<ul class=\"datum-entries\">{entries}</ul>")
        }
    }
}

pub fn is_web_address(address: &str) -> bool {
    address.starts_with("http://") || address.starts_with("https://")
}

/// The host of a web address, which is short enough to show.
pub fn host_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or(rest);
    let host = host.rsplit('@').next().unwrap_or(host);
    if host.is_empty() {
        address
    } else {
        host
    }
}

/// A colour from the database as a CSS colour. Anything else must not get into a style.
fn safe_color(raw: &str) -> Option<String> {
    let hex = raw.trim().trim_start_matches('#');
    let is_color = matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit());
    is_color.then(|| format!("#{hex}"))
}

pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escaped text that keeps its line breaks.
pub fn esc_lines(s: &str) -> String {
    esc(s).replace('\n', "<br>")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn counts_are_grouped_and_have_the_right_noun() {
        for (count, text) in [
            (0, "0 items"),
            (1, "1 item"),
            (999, "999 items"),
            (2052, "2,052 items"),
            (1_234_567, "1,234,567 items"),
        ] {
            assert_eq!(count_of(count, "item", "items"), text);
        }
    }

    /// The variables of the first rule of `css` that starts with `selector`, with the names behind
    /// `var()` replaced by what `more` and the rule itself say.
    fn variables(
        css: &str,
        selector: &str,
        more: &HashMap<String, String>,
    ) -> HashMap<String, String> {
        let start = css.find(selector).expect("the rule") + selector.len();
        let rule = css[start..].split('}').next().unwrap_or_default();
        let mut all = more.clone();
        for declaration in rule.split(';') {
            // Without a comment before it
            let declaration = declaration.rsplit("*/").next().unwrap_or_default().trim();
            if let Some((name, value)) = declaration
                .strip_prefix("--")
                .and_then(|d| d.split_once(':'))
            {
                all.insert(name.to_string(), value.trim().to_string());
            }
        }
        all
    }

    #[test]
    fn the_site_has_the_colors_of_the_app() {
        let app_css = include_str!("../../../../web/styles/tokens.css");
        let none = HashMap::new();
        let app_light = variables(app_css, "\n:root {", &none);
        let app_dark = variables(
            app_css,
            "\n:root:where([data-theme=\"dark\"], .theme-dark) {",
            &app_light,
        );
        let site_light = variables(STATIC_CSS, "\n:root {", &none);
        let site_dark = variables(
            STATIC_CSS,
            "(prefers-color-scheme: dark) {\n  :root {",
            &site_light,
        );
        for (theme, app, site) in [
            ("light", app_light, site_light),
            ("dark", app_dark, site_dark),
        ] {
            for (name, value) in &site {
                // The bar of the site has its own height
                if name == "top-height" {
                    continue;
                }
                let mut expected = app
                    .get(name)
                    .unwrap_or_else(|| panic!("{name} is not a token of the app"));
                while let Some(other) = expected.strip_prefix("var(--") {
                    expected = &app[other.trim_end_matches(')')];
                }
                assert_eq!(value, expected, "{theme}: {name}");
            }
        }
    }

    #[test]
    fn only_colors_get_into_styles() {
        assert_eq!(safe_color("ff0000").as_deref(), Some("#ff0000"));
        assert_eq!(safe_color(" #AbC ").as_deref(), Some("#AbC"));
        for raw in ["", "#ff00", "red;x:y", "\"><b>", "ff000g"] {
            assert_eq!(safe_color(raw), None, "{raw}");
        }
    }

    #[test]
    fn links_show_the_host_that_they_lead_to() {
        for (address, host) in [
            ("https://shop.example.test/a?b", "shop.example.test"),
            ("http://shop.example.test:8080", "shop.example.test:8080"),
            ("https://good.test@bad.test/x", "bad.test"),
            ("https://bad.test\\@good.test/", "bad.test"),
            ("https://", "https://"),
        ] {
            assert_eq!(host_of(address), host);
        }
    }

    /// The website must not load anything from another host.
    #[test]
    fn static_files_name_no_other_host() {
        for text in [STATIC_CSS, STATIC_JS] {
            let addresses = text.matches("://").count();
            let namespaces = text.matches("http://www.w3.org/2000/svg").count();
            assert_eq!(addresses, namespaces);
        }
        for name in ["cooper-hewitt-bold.woff2", "figtree.woff2"] {
            assert!(FONTS.iter().any(|(font, _)| *font == name));
            assert!(STATIC_CSS.contains(&format!("url(\"fonts/{name}\")")));
        }
    }
}
