use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use base64::Engine as _;
use ego_tree::NodeRef;
use koillection_shared::{is_web_address, ScrapeResultDto, ScrapedDatumDto, ScraperHeaderDto};
use regex::Regex;
use scraper::{Html, Node};
use sxd_document::dom::{Document, Element};
use sxd_document::Package;
use sxd_xpath::nodeset::Node as XPathNode;
use sxd_xpath::{Context, Factory, Value as XPathValue};
use url::Url;

use crate::services::image_download::{
    download_image, DownloadedImage, ImageDownloadError, IMAGE_DOWNLOAD_LIMITS,
};
use crate::services::ssrf::{
    ssrf_safe_get, AllowedLocalServers, DownloadLimits, FetchError, FetchedResource,
};
use crate::services::text_encoding::{decode_html, decode_json};

const DOWNLOAD_LIMITS: DownloadLimits = DownloadLimits {
    max_bytes: 10 * 1024 * 1024,
    timeout: Duration::from_secs(10),
};

static TEMPLATE_PLACEHOLDER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"#(.*?)#").expect("valid template placeholder regex"));

static SCRIPT_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<script\b[^>]*>.*?</script>").expect("valid script regex"));

static TEMPLATE_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<template\b[^>]*>.*?</template>").expect("valid template regex")
});

static NOSCRIPT_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<noscript\b[^>]*>.*?</noscript>").expect("valid noscript regex")
});

static WHITESPACE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \n\r\t\x0C]+").expect("valid whitespace regex"));

static PRICE_STRIP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^0-9.,]").expect("valid price strip regex"));

static PRICE_DECIMAL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.*)[.,](\d{1,2})$").expect("valid price decimal regex"));

static WISH_PRICE_STRIP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^0-9.,-]+").expect("valid wish price strip regex"));

/// For all images of one scrape together. They stay in memory until the answer is sent.
const SCRAPE_IMAGE_LIMITS: DownloadLimits = DownloadLimits {
    max_bytes: 20 * 1024 * 1024,
    timeout: Duration::from_secs(30),
};

/// Abstraction over HTTP fetching so unit tests can inject a deterministic mock transport.
pub trait ScrapeTransport: Send + Sync {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(String, String)],
    ) -> Pin<Box<dyn Future<Output = Result<FetchedResource, String>> + Send + 'a>>;

    fn fetch_image<'a>(
        &'a self,
        url: &'a str,
        limits: DownloadLimits,
    ) -> Pin<Box<dyn Future<Output = Result<DownloadedImage, ImageDownloadError>> + Send + 'a>>;
}

/// Production HTTP transport using the SSRF-guarded `reqwest` client.
#[derive(Debug, Default, Clone)]
pub struct LiveScrapeTransport {
    pub allowed_local_servers: AllowedLocalServers,
}

impl ScrapeTransport for LiveScrapeTransport {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(String, String)],
    ) -> Pin<Box<dyn Future<Output = Result<FetchedResource, String>> + Send + 'a>> {
        Box::pin(async move {
            ssrf_safe_get(url, headers, DOWNLOAD_LIMITS, &self.allowed_local_servers)
                .await
                .map_err(|err| format!("Scraping error: {err}"))
        })
    }

    fn fetch_image<'a>(
        &'a self,
        url: &'a str,
        limits: DownloadLimits,
    ) -> Pin<Box<dyn Future<Output = Result<DownloadedImage, ImageDownloadError>> + Send + 'a>>
    {
        Box::pin(download_image(url, limits, &self.allowed_local_servers))
    }
}

/// Definition of a scraper passed into the pure execution engine.
#[derive(Debug, Clone)]
pub struct ScraperDefinition {
    pub scraper_type: String,
    pub content_type: String,
    pub name_path: Option<String>,
    pub image_path: Option<String>,
    pub price_path: Option<String>,
    pub headers: Vec<ScraperHeaderDto>,
    pub data_paths: Vec<ScraperPathSpec>,
}

#[derive(Debug, Clone)]
pub struct ScraperPathSpec {
    pub id: String,
    pub name: String,
    pub path_type: String,
    pub path: String,
    pub position: i32,
}

#[derive(Debug, Clone)]
pub enum ScrapeSource {
    Url(String),
    File(Vec<u8>),
}

#[derive(Debug, Clone)]
pub struct ScrapeExecutionOptions {
    pub source: ScrapeSource,
    pub scrap_name: bool,
    pub scrap_image: bool,
    pub scrap_price: bool,
    pub data_path_ids: Option<HashSet<String>>,
    pub download_image: bool,
}

/// Executes a scraper definition against either a remote URL (via `transport`) or uploaded file bytes.
pub async fn execute_scrape<T: ScrapeTransport>(
    def: &ScraperDefinition,
    opts: &ScrapeExecutionOptions,
    transport: &T,
) -> Result<ScrapeResultDto, String> {
    let fetched;
    let (body, content_type, final_url) = match &opts.source {
        ScrapeSource::File(bytes) => (bytes, None, None),
        ScrapeSource::Url(url) => {
            let mut headers: Vec<(String, String)> = Vec::new();
            if def.content_type == "json" {
                headers.push(("Accept".to_string(), "application/json".to_string()));
            }
            for h in &def.headers {
                if !h.header.trim().is_empty() {
                    headers.push((h.header.clone(), h.value.clone()));
                }
            }
            fetched = transport.fetch(url, &headers).await?;
            if fetched.status >= 400 {
                let prefix = if def.content_type == "json" {
                    "API error"
                } else {
                    "Scraping error"
                };
                return Err(format!("{prefix}: {}", fetched.status));
            }
            (
                &fetched.body,
                fetched.content_type.as_deref(),
                Some(fetched.final_url.as_str()),
            )
        }
    };

    let mut result = match def.content_type.as_str() {
        "html" => {
            let html = decode_html(body, content_type);
            scrape_html(def, opts, &html, final_url)?
        }
        "json" => {
            let json = decode_json(body)
                .map_err(|_| "Invalid JSON response: the text is not valid UTF-8".to_string())?;
            scrape_json(def, opts, json, final_url)?
        }
        other => return Err(format!("Unsupported scraper content type: {other}")),
    };

    if let ScrapeSource::Url(url) = &opts.source {
        result.scraped_url = Some(url.clone());
    }

    if opts.download_image {
        download_images(&mut result, transport, SCRAPE_IMAGE_LIMITS).await;
    }

    Ok(result)
}

/// Downloads the images that were found, one after the other. `limits` apply to all of them
/// together. An image that cannot be downloaded only adds a warning.
async fn download_images<T: ScrapeTransport>(
    result: &mut ScrapeResultDto,
    transport: &T,
    limits: DownloadLimits,
) {
    let deadline = Instant::now() + limits.timeout;
    let mut free_bytes = limits.max_bytes;

    let main = result.image.as_deref().map(|address| {
        let name = "The image".to_string();
        (name, address, &mut result.image_data_url)
    });
    let fields = result.data.iter_mut().filter_map(|datum| {
        let name = format!("The image of \"{}\"", datum.label);
        Some((name, datum.image_url.as_deref()?, &mut datum.image_data_url))
    });
    for (name, address, data_url) in main.into_iter().chain(fields) {
        let free_time = deadline.saturating_duration_since(Instant::now());
        // A fast download can finish even with a timeout of zero, so it must not start
        let image = if free_time.is_zero() {
            Err(FetchError::TimedOut.into())
        } else if free_bytes == 0 {
            Err(FetchError::TooLarge.into())
        } else {
            let limits = DownloadLimits {
                max_bytes: IMAGE_DOWNLOAD_LIMITS.max_bytes.min(free_bytes),
                timeout: IMAGE_DOWNLOAD_LIMITS.timeout.min(free_time),
            };
            transport.fetch_image(address, limits).await
        };
        match image {
            Ok(image) => {
                free_bytes = free_bytes.saturating_sub(image.bytes.len());
                let encoded = base64::engine::general_purpose::STANDARD.encode(&image.bytes);
                *data_url = Some(format!("data:{};base64,{encoded}", image.mime_type));
            }
            Err(err) => result
                .warnings
                .push(format!("{name} could not be downloaded: {err}")),
        }
    }
}

fn scrape_html(
    def: &ScraperDefinition,
    opts: &ScrapeExecutionOptions,
    raw_html: &str,
    scraped_url: Option<&str>,
) -> Result<ScrapeResultDto, String> {
    let cleaned = strip_non_visible_html(raw_html);
    let package = html_to_sxd_package(&cleaned);
    let doc = package.as_document();

    let name = if opts.scrap_name {
        def.name_path
            .as_deref()
            .and_then(|tpl| extract_xpath_template(tpl, "text", &doc, scraped_url))
    } else {
        None
    };

    let image = if opts.scrap_image {
        def.image_path
            .as_deref()
            .and_then(|tpl| extract_xpath_template(tpl, "text", &doc, scraped_url))
            .and_then(|v| guess_host(Some(&v), scraped_url))
    } else {
        None
    };

    let price = if opts.scrap_price && def.scraper_type == "wish" {
        def.price_path
            .as_deref()
            .and_then(|tpl| extract_xpath_template(tpl, "text", &doc, scraped_url))
            .map(|p| WISH_PRICE_STRIP_RE.replace_all(&p, "").into_owned())
            .filter(|p| !p.is_empty())
    } else {
        None
    };

    let mut data = Vec::new();
    for path in &def.data_paths {
        if let Some(ref allowed) = opts.data_path_ids {
            if !allowed.contains(&path.id) {
                continue;
            }
        }
        let extracted = extract_xpath_template(&path.path, &path.path_type, &doc, scraped_url);
        let (value, image_url) = if path.path_type == "image" {
            (None, extracted)
        } else {
            (extracted, None)
        };
        data.push(ScrapedDatumDto {
            label: path.name.clone(),
            datum_type: path.path_type.clone(),
            value,
            image_url,
            image_data_url: None,
            position: path.position,
        });
    }

    Ok(ScrapeResultDto {
        name,
        image,
        image_data_url: None,
        price,
        scraped_url: None,
        data,
        warnings: Vec::new(),
    })
}

fn scrape_json(
    def: &ScraperDefinition,
    opts: &ScrapeExecutionOptions,
    raw_json: &str,
    scraped_url: Option<&str>,
) -> Result<ScrapeResultDto, String> {
    let json_val: serde_json::Value =
        serde_json::from_str(raw_json).map_err(|err| format!("Invalid JSON response: {err}"))?;
    let jmes_var = jmespath::Variable::try_from(json_val)
        .map_err(|err| format!("Invalid JSON response: {err}"))?;

    let name = if opts.scrap_name {
        def.name_path
            .as_deref()
            .and_then(|tpl| extract_jmespath_template(tpl, "text", &jmes_var, scraped_url))
    } else {
        None
    };

    let image = if opts.scrap_image {
        def.image_path
            .as_deref()
            .and_then(|tpl| extract_jmespath_template(tpl, "text", &jmes_var, scraped_url))
            .and_then(|v| guess_host(Some(&v), scraped_url))
    } else {
        None
    };

    let price = if opts.scrap_price && def.scraper_type == "wish" {
        def.price_path
            .as_deref()
            .and_then(|tpl| extract_jmespath_template(tpl, "text", &jmes_var, scraped_url))
            .map(|p| WISH_PRICE_STRIP_RE.replace_all(&p, "").into_owned())
            .filter(|p| !p.is_empty())
    } else {
        None
    };

    let mut data = Vec::new();
    for path in &def.data_paths {
        if let Some(ref allowed) = opts.data_path_ids {
            if !allowed.contains(&path.id) {
                continue;
            }
        }
        let extracted =
            extract_jmespath_template(&path.path, &path.path_type, &jmes_var, scraped_url);
        let (value, image_url) = if path.path_type == "image" {
            (None, extracted)
        } else {
            (extracted, None)
        };
        data.push(ScrapedDatumDto {
            label: path.name.clone(),
            datum_type: path.path_type.clone(),
            value,
            image_url,
            image_data_url: None,
            position: path.position,
        });
    }

    Ok(ScrapeResultDto {
        name,
        image,
        image_data_url: None,
        price,
        scraped_url: None,
        data,
        warnings: Vec::new(),
    })
}

/// Strips `<script>`, `<template>`, and `<noscript>` blocks before HTML parsing.
pub fn strip_non_visible_html(html: &str) -> String {
    let s1 = SCRIPT_TAG_RE.replace_all(html, "");
    let s2 = TEMPLATE_TAG_RE.replace_all(&s1, "");
    NOSCRIPT_TAG_RE.replace_all(&s2, "").into_owned()
}

/// Parses an HTML5 document with `scraper` (`html5ever`) and converts it into an
/// `sxd_document::Package` suitable for full XPath 1.0 evaluation via `sxd-xpath`.
pub fn html_to_sxd_package(html: &str) -> Package {
    let parsed = Html::parse_document(html);
    let package = Package::new();
    let doc = package.as_document();

    let root_node = parsed.tree.root();
    let mut attached_root = false;
    for child in root_node.children() {
        if let Node::Element(el) = child.value() {
            if is_skipped_tag(el.name()) {
                continue;
            }
            let sxd_el = build_sxd_element(&doc, child);
            doc.root().append_child(sxd_el);
            attached_root = true;
            break;
        }
    }

    if !attached_root {
        let fallback = doc.create_element("html");
        doc.root().append_child(fallback);
    }

    package
}

fn is_skipped_tag(tag_name: &str) -> bool {
    tag_name.eq_ignore_ascii_case("script")
        || tag_name.eq_ignore_ascii_case("template")
        || tag_name.eq_ignore_ascii_case("noscript")
}

fn sanitize_xml_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for (idx, ch) in raw.chars().enumerate() {
        let valid = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')
        };
        if valid {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "_".to_string()
    } else {
        out
    }
}

fn build_sxd_element<'d>(doc: &Document<'d>, node: NodeRef<'_, Node>) -> Element<'d> {
    let el_name = match node.value() {
        Node::Element(el) => sanitize_xml_name(el.name()),
        _ => "div".to_string(),
    };
    let sxd_el = doc.create_element(el_name.as_str());

    if let Node::Element(el) = node.value() {
        let mut seen_attrs = HashSet::new();
        for (attr_name, attr_val) in el.attrs() {
            // Skip XML namespace declarations so plain unprefixed XPath expressions like `//h1` always match.
            if attr_name.eq_ignore_ascii_case("xmlns") || attr_name.starts_with("xmlns:") {
                continue;
            }
            let safe_attr = sanitize_xml_name(attr_name);
            if seen_attrs.insert(safe_attr.clone()) {
                sxd_el.set_attribute_value(safe_attr.as_str(), attr_val);
            }
        }
    }

    for child in node.children() {
        match child.value() {
            Node::Element(el) => {
                if !is_skipped_tag(el.name()) {
                    let child_el = build_sxd_element(doc, child);
                    sxd_el.append_child(child_el);
                }
            }
            Node::Text(text) => {
                let txt = doc.create_text(text.text.as_ref());
                sxd_el.append_child(txt);
            }
            _ => {}
        }
    }

    sxd_el
}

/// Evaluates an XPath `#...#` template string against an `sxd_document::Document`.
pub fn extract_xpath_template(
    template: &str,
    datum_type: &str,
    doc: &Document<'_>,
    scraped_url: Option<&str>,
) -> Option<String> {
    if template.is_empty() {
        return None;
    }

    let expressions: Vec<&str> = TEMPLATE_PLACEHOLDER_RE
        .captures_iter(template)
        .filter_map(|cap| cap.get(1).map(|m| m.as_str()))
        .collect();

    if expressions.is_empty() {
        return format_values(&[template.to_string()], datum_type, scraped_url);
    }

    let factory = Factory::new();
    let context = Context::new();
    let mut values: Vec<String> = Vec::new();

    for expr in expressions {
        let placeholder = format!("#{expr}#");
        let results = evaluate_single_xpath(&factory, &context, doc, expr);

        for (idx, result) in results.into_iter().enumerate() {
            if idx < values.len() {
                values[idx] = values[idx].replace(&placeholder, &result);
            } else {
                values.push(template.replace(&placeholder, &result));
            }
        }

        for val in &mut values {
            *val = val.replace(&placeholder, "");
        }
    }

    format_values(&values, datum_type, scraped_url)
}

/// Text as a browser shows it, like `Crawler::text` in the PHP version. Non-breaking spaces stay.
fn collapse_whitespace(text: &str) -> String {
    WHITESPACE_RE
        .replace_all(text, " ")
        .trim_matches(' ')
        .to_string()
}

fn evaluate_single_xpath(
    factory: &Factory,
    context: &Context<'_>,
    doc: &Document<'_>,
    expr: &str,
) -> Vec<String> {
    let Ok(Some(xpath)) = factory.build(expr.trim()) else {
        return Vec::new();
    };
    let Ok(value) = xpath.evaluate(context, doc.root()) else {
        return Vec::new();
    };

    match value {
        XPathValue::Nodeset(ns) => ns
            .document_order()
            .into_iter()
            .map(|node| match node {
                XPathNode::Attribute(_) => node.string_value().trim().to_string(),
                _ => collapse_whitespace(&node.string_value()),
            })
            .collect(),
        XPathValue::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Vec::new()
            } else {
                vec![trimmed.to_string()]
            }
        }
        XPathValue::Number(n) => {
            if n.is_nan() {
                Vec::new()
            } else if n.fract() == 0.0 {
                vec![format!("{}", n as i64)]
            } else {
                vec![n.to_string()]
            }
        }
        XPathValue::Boolean(b) => vec![if b { "true" } else { "false" }.to_string()],
    }
}

/// Evaluates a JMESPath `#...#` template string against a parsed JSON value.
pub fn extract_jmespath_template(
    template: &str,
    datum_type: &str,
    json_var: &jmespath::Variable,
    scraped_url: Option<&str>,
) -> Option<String> {
    if template.is_empty() {
        return None;
    }

    let expressions: Vec<&str> = TEMPLATE_PLACEHOLDER_RE
        .captures_iter(template)
        .filter_map(|cap| cap.get(1).map(|m| m.as_str()))
        .collect();

    if expressions.is_empty() {
        return format_values(&[template.to_string()], datum_type, scraped_url);
    }

    let mut values: Vec<String> = Vec::new();

    for expr in expressions {
        let placeholder = format!("#{expr}#");
        let results = evaluate_single_jmespath(expr, json_var);

        for (idx, result) in results.into_iter().enumerate() {
            if idx < values.len() {
                values[idx] = values[idx].replace(&placeholder, &result);
            } else {
                values.push(template.replace(&placeholder, &result));
            }
        }

        for val in &mut values {
            *val = val.replace(&placeholder, "");
        }
    }

    format_values(&values, datum_type, scraped_url)
}

fn evaluate_single_jmespath(expr: &str, json_var: &jmespath::Variable) -> Vec<String> {
    let Ok(compiled) = jmespath::compile(expr.trim()) else {
        return Vec::new();
    };
    let Ok(found) = compiled.search(json_var) else {
        return Vec::new();
    };

    match found.as_ref() {
        jmespath::Variable::Null => Vec::new(),
        jmespath::Variable::Array(items) => items
            .iter()
            .filter_map(|v| jmespath_var_to_string(v))
            .collect(),
        other => jmespath_var_to_string(other).into_iter().collect(),
    }
}

fn jmespath_var_to_string(var: &jmespath::Variable) -> Option<String> {
    match var {
        jmespath::Variable::Null => None,
        jmespath::Variable::String(s) => Some(s.clone()),
        jmespath::Variable::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
        jmespath::Variable::Number(n) => Some(n.to_string()),
        other => serde_json::to_string(other).ok(),
    }
}

/// Resolves relative URLs against the scraped source URL (matching `ContentScraper::guessHost`).
/// Other addresses than `http` and `https` are dropped: `javascript:` links would run code.
pub fn guess_host(raw_url: Option<&str>, scraped_url: Option<&str>) -> Option<String> {
    let candidate = raw_url?.trim();
    if candidate.is_empty() {
        return None;
    }

    let address = match Url::parse(candidate) {
        Ok(absolute) => absolute,
        Err(_) => Url::parse(scraped_url?.trim()).ok()?.join(candidate).ok()?,
    };
    Some(address.to_string()).filter(|address| is_web_address(address))
}

/// Post-processes extracted values according to the target `DatumType` (matching `ContentScraper::formatValues`).
pub fn format_values(
    values: &[String],
    datum_type: &str,
    scraped_url: Option<&str>,
) -> Option<String> {
    if values.is_empty() {
        return None;
    }

    match datum_type {
        "text" => {
            let unique = dedup_preserve_order(values);
            if unique.is_empty() {
                None
            } else {
                Some(unique.join(", "))
            }
        }
        "list" => {
            let unique = dedup_preserve_order(values);
            if unique.is_empty() {
                None
            } else {
                serde_json::to_string(&unique).ok()
            }
        }
        "textarea" => values.first().cloned(),
        "country" => values.first().and_then(|v| match_country_code(v)),
        "price" => values.first().and_then(|v| normalize_price(v)),
        "image" | "link" => values
            .first()
            .and_then(|v| guess_host(Some(v.as_str()), scraped_url)),
        _ => None,
    }
}

fn dedup_preserve_order(values: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for v in values {
        if seen.insert(v.clone()) {
            out.push(v.clone());
        }
    }
    out
}

/// Normalizes scraped price strings (e.g. `"$1,234.50"` -> `"1234.50"`, `"19,99 €"` -> `"19.99"`).
pub fn normalize_price(raw: &str) -> Option<String> {
    let stripped = PRICE_STRIP_RE.replace_all(raw, "");
    if stripped.is_empty() {
        return None;
    }
    let normalized = if let Some(caps) = PRICE_DECIMAL_RE.captures(&stripped) {
        let int_part = caps[1].replace(['.', ','], "");
        let dec_part = &caps[2];
        format!("{int_part}.{dec_part}")
    } else {
        stripped.replace(['.', ','], "")
    };

    if normalized.parse::<f64>().is_ok() {
        Some(normalized)
    } else {
        None
    }
}

/// Matches an ISO 3166-1 alpha-2 code, alpha-3 code, or English country name (case-insensitive)
/// and returns the canonical uppercase alpha-2 code.
pub fn match_country_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 2 {
        if let Some((a2, _, _)) = COUNTRIES.iter().find(|(a2, _, _)| *a2 == upper) {
            return Some((*a2).to_string());
        }
    }
    if upper.len() == 3 {
        if let Some((a2, _, _)) = COUNTRIES.iter().find(|(_, a3, _)| *a3 == upper) {
            return Some((*a2).to_string());
        }
    }

    // The PHP version knows names such as "St. Pierre & Miquelon"
    let lower = trimmed
        .to_lowercase()
        .replace(" & ", " and ")
        .replace("st. ", "saint ");
    if let Some((a2, _, _)) = COUNTRIES
        .iter()
        .find(|(_, _, name)| name.to_lowercase() == lower)
    {
        return Some((*a2).to_string());
    }

    // Common aliases used on websites
    match lower.as_str() {
        "usa" | "u.s.a." | "united states of america" | "us" => Some("US".to_string()),
        "uk" | "great britain" | "england" => Some("GB".to_string()),
        "south korea" | "korea, republic of" => Some("KR".to_string()),
        "north korea" => Some("KP".to_string()),
        "russia" | "russian federation" => Some("RU".to_string()),
        "czech republic" => Some("CZ".to_string()),
        "taiwan" => Some("TW".to_string()),
        "vietnam" => Some("VN".to_string()),
        _ => None,
    }
}

/// ISO 3166-1 country table: `(alpha2, alpha3, english_name)`.
const COUNTRIES: &[(&str, &str, &str)] = &[
    ("AF", "AFG", "Afghanistan"),
    ("AX", "ALA", "Åland Islands"),
    ("AL", "ALB", "Albania"),
    ("DZ", "DZA", "Algeria"),
    ("AS", "ASM", "American Samoa"),
    ("AD", "AND", "Andorra"),
    ("AO", "AGO", "Angola"),
    ("AI", "AIA", "Anguilla"),
    ("AQ", "ATA", "Antarctica"),
    ("AG", "ATG", "Antigua and Barbuda"),
    ("AR", "ARG", "Argentina"),
    ("AM", "ARM", "Armenia"),
    ("AW", "ABW", "Aruba"),
    ("AU", "AUS", "Australia"),
    ("AT", "AUT", "Austria"),
    ("AZ", "AZE", "Azerbaijan"),
    ("BS", "BHS", "Bahamas"),
    ("BH", "BHR", "Bahrain"),
    ("BD", "BGD", "Bangladesh"),
    ("BB", "BRB", "Barbados"),
    ("BY", "BLR", "Belarus"),
    ("BE", "BEL", "Belgium"),
    ("BZ", "BLZ", "Belize"),
    ("BJ", "BEN", "Benin"),
    ("BM", "BMU", "Bermuda"),
    ("BT", "BTN", "Bhutan"),
    ("BO", "BOL", "Bolivia"),
    ("BA", "BIH", "Bosnia and Herzegovina"),
    ("BW", "BWA", "Botswana"),
    ("BR", "BRA", "Brazil"),
    ("BN", "BRN", "Brunei"),
    ("BG", "BGR", "Bulgaria"),
    ("BF", "BFA", "Burkina Faso"),
    ("BI", "BDI", "Burundi"),
    ("CV", "CPV", "Cape Verde"),
    ("KH", "KHM", "Cambodia"),
    ("CM", "CMR", "Cameroon"),
    ("CA", "CAN", "Canada"),
    ("CF", "CAF", "Central African Republic"),
    ("TD", "TCD", "Chad"),
    ("CL", "CHL", "Chile"),
    ("CN", "CHN", "China"),
    ("CO", "COL", "Colombia"),
    ("KM", "COM", "Comoros"),
    ("CG", "COG", "Congo"),
    ("CD", "COD", "Democratic Republic of the Congo"),
    ("CR", "CRI", "Costa Rica"),
    ("CI", "CIV", "Côte d'Ivoire"),
    ("HR", "HRV", "Croatia"),
    ("CU", "CUB", "Cuba"),
    ("CY", "CYP", "Cyprus"),
    ("CZ", "CZE", "Czechia"),
    ("DK", "DNK", "Denmark"),
    ("DJ", "DJI", "Djibouti"),
    ("DM", "DMA", "Dominica"),
    ("DO", "DOM", "Dominican Republic"),
    ("EC", "ECU", "Ecuador"),
    ("EG", "EGY", "Egypt"),
    ("SV", "SLV", "El Salvador"),
    ("GQ", "GNQ", "Equatorial Guinea"),
    ("ER", "ERI", "Eritrea"),
    ("EE", "EST", "Estonia"),
    ("SZ", "SWZ", "Eswatini"),
    ("ET", "ETH", "Ethiopia"),
    ("FJ", "FJI", "Fiji"),
    ("FI", "FIN", "Finland"),
    ("FR", "FRA", "France"),
    ("GA", "GAB", "Gabon"),
    ("GM", "GMB", "Gambia"),
    ("GE", "GEO", "Georgia"),
    ("DE", "DEU", "Germany"),
    ("GH", "GHA", "Ghana"),
    ("GR", "GRC", "Greece"),
    ("GD", "GRD", "Grenada"),
    ("GT", "GTM", "Guatemala"),
    ("GN", "GIN", "Guinea"),
    ("GW", "GNB", "Guinea-Bissau"),
    ("GY", "GUY", "Guyana"),
    ("HT", "HTI", "Haiti"),
    ("HN", "HND", "Honduras"),
    ("HK", "HKG", "Hong Kong"),
    ("HU", "HUN", "Hungary"),
    ("IS", "ISL", "Iceland"),
    ("IN", "IND", "India"),
    ("ID", "IDN", "Indonesia"),
    ("IR", "IRN", "Iran"),
    ("IQ", "IRQ", "Iraq"),
    ("IE", "IRL", "Ireland"),
    ("IL", "ISR", "Israel"),
    ("IT", "ITA", "Italy"),
    ("JM", "JAM", "Jamaica"),
    ("JP", "JPN", "Japan"),
    ("JO", "JOR", "Jordan"),
    ("KZ", "KAZ", "Kazakhstan"),
    ("KE", "KEN", "Kenya"),
    ("KI", "KIR", "Kiribati"),
    ("KP", "PRK", "North Korea"),
    ("KR", "KOR", "South Korea"),
    ("KW", "KWT", "Kuwait"),
    ("KG", "KGZ", "Kyrgyzstan"),
    ("LA", "LAO", "Laos"),
    ("LV", "LVA", "Latvia"),
    ("LB", "LBN", "Lebanon"),
    ("LS", "LSO", "Lesotho"),
    ("LR", "LBR", "Liberia"),
    ("LY", "LBY", "Libya"),
    ("LI", "LIE", "Liechtenstein"),
    ("LT", "LTU", "Lithuania"),
    ("LU", "LUX", "Luxembourg"),
    ("MO", "MAC", "Macao"),
    ("MG", "MDG", "Madagascar"),
    ("MW", "MWI", "Malawi"),
    ("MY", "MYS", "Malaysia"),
    ("MV", "MDV", "Maldives"),
    ("ML", "MLI", "Mali"),
    ("MT", "MLT", "Malta"),
    ("MH", "MHL", "Marshall Islands"),
    ("MR", "MRT", "Mauritania"),
    ("MU", "MUS", "Mauritius"),
    ("MX", "MEX", "Mexico"),
    ("FM", "FSM", "Micronesia"),
    ("MD", "MDA", "Moldova"),
    ("MC", "MCO", "Monaco"),
    ("MN", "MNG", "Mongolia"),
    ("ME", "MNE", "Montenegro"),
    ("MA", "MAR", "Morocco"),
    ("MZ", "MOZ", "Mozambique"),
    ("MM", "MMR", "Myanmar"),
    ("NA", "NAM", "Namibia"),
    ("NR", "NRU", "Nauru"),
    ("NP", "NPL", "Nepal"),
    ("NL", "NLD", "Netherlands"),
    ("NZ", "NZL", "New Zealand"),
    ("NI", "NIC", "Nicaragua"),
    ("NE", "NER", "Niger"),
    ("NG", "NGA", "Nigeria"),
    ("MK", "MKD", "North Macedonia"),
    ("NO", "NOR", "Norway"),
    ("OM", "OMN", "Oman"),
    ("PK", "PAK", "Pakistan"),
    ("PW", "PLW", "Palau"),
    ("PS", "PSE", "Palestine"),
    ("PA", "PAN", "Panama"),
    ("PG", "PNG", "Papua New Guinea"),
    ("PY", "PRY", "Paraguay"),
    ("PE", "PER", "Peru"),
    ("PH", "PHL", "Philippines"),
    ("PL", "POL", "Poland"),
    ("PT", "PRT", "Portugal"),
    ("PR", "PRI", "Puerto Rico"),
    ("QA", "QAT", "Qatar"),
    ("RO", "ROU", "Romania"),
    ("RU", "RUS", "Russia"),
    ("RW", "RWA", "Rwanda"),
    ("KN", "KNA", "Saint Kitts and Nevis"),
    ("LC", "LCA", "Saint Lucia"),
    ("VC", "VCT", "Saint Vincent and the Grenadines"),
    ("WS", "WSM", "Samoa"),
    ("SM", "SMR", "San Marino"),
    ("ST", "STP", "Sao Tome and Principe"),
    ("SA", "SAU", "Saudi Arabia"),
    ("SN", "SEN", "Senegal"),
    ("RS", "SRB", "Serbia"),
    ("SC", "SYC", "Seychelles"),
    ("SL", "SLE", "Sierra Leone"),
    ("SG", "SGP", "Singapore"),
    ("SK", "SVK", "Slovakia"),
    ("SI", "SVN", "Slovenia"),
    ("SB", "SLB", "Solomon Islands"),
    ("SO", "SOM", "Somalia"),
    ("ZA", "ZAF", "South Africa"),
    ("SS", "SSD", "South Sudan"),
    ("ES", "ESP", "Spain"),
    ("LK", "LKA", "Sri Lanka"),
    ("SD", "SDN", "Sudan"),
    ("SR", "SUR", "Suriname"),
    ("SE", "SWE", "Sweden"),
    ("CH", "CHE", "Switzerland"),
    ("SY", "SYR", "Syria"),
    ("TW", "TWN", "Taiwan"),
    ("TJ", "TJK", "Tajikistan"),
    ("TZ", "TZA", "Tanzania"),
    ("TH", "THA", "Thailand"),
    ("TL", "TLS", "Timor-Leste"),
    ("TG", "TGO", "Togo"),
    ("TO", "TON", "Tonga"),
    ("TT", "TTO", "Trinidad and Tobago"),
    ("TN", "TUN", "Tunisia"),
    ("TR", "TUR", "Turkey"),
    ("TM", "TKM", "Turkmenistan"),
    ("TV", "TUV", "Tuvalu"),
    ("UG", "UGA", "Uganda"),
    ("UA", "UKR", "Ukraine"),
    ("AE", "ARE", "United Arab Emirates"),
    ("GB", "GBR", "United Kingdom"),
    ("US", "USA", "United States"),
    ("UY", "URY", "Uruguay"),
    ("UZ", "UZB", "Uzbekistan"),
    ("VU", "VUT", "Vanuatu"),
    ("VA", "VAT", "Vatican City"),
    ("VE", "VEN", "Venezuela"),
    ("VN", "VNM", "Vietnam"),
    ("YE", "YEM", "Yemen"),
    ("ZM", "ZMB", "Zambia"),
    ("ZW", "ZWE", "Zimbabwe"),
    ("BL", "BLM", "Saint Barthélemy"),
    ("BQ", "BES", "Caribbean Netherlands"),
    ("BV", "BVT", "Bouvet Island"),
    ("CC", "CCK", "Cocos (Keeling) Islands"),
    ("CK", "COK", "Cook Islands"),
    ("CW", "CUW", "Curaçao"),
    ("CX", "CXR", "Christmas Island"),
    ("EH", "ESH", "Western Sahara"),
    ("FK", "FLK", "Falkland Islands"),
    ("FO", "FRO", "Faroe Islands"),
    ("GF", "GUF", "French Guiana"),
    ("GG", "GGY", "Guernsey"),
    ("GI", "GIB", "Gibraltar"),
    ("GL", "GRL", "Greenland"),
    ("GP", "GLP", "Guadeloupe"),
    ("GS", "SGS", "South Georgia and the South Sandwich Islands"),
    ("GU", "GUM", "Guam"),
    ("HM", "HMD", "Heard Island and McDonald Islands"),
    ("IM", "IMN", "Isle of Man"),
    ("IO", "IOT", "British Indian Ocean Territory"),
    ("JE", "JEY", "Jersey"),
    ("KY", "CYM", "Cayman Islands"),
    ("MF", "MAF", "Saint Martin"),
    ("MP", "MNP", "Northern Mariana Islands"),
    ("MQ", "MTQ", "Martinique"),
    ("MS", "MSR", "Montserrat"),
    ("NC", "NCL", "New Caledonia"),
    ("NF", "NFK", "Norfolk Island"),
    ("NU", "NIU", "Niue"),
    ("PF", "PYF", "French Polynesia"),
    ("PM", "SPM", "Saint Pierre and Miquelon"),
    ("PN", "PCN", "Pitcairn Islands"),
    ("RE", "REU", "Réunion"),
    ("SH", "SHN", "Saint Helena"),
    ("SJ", "SJM", "Svalbard and Jan Mayen"),
    ("SX", "SXM", "Sint Maarten"),
    ("TC", "TCA", "Turks and Caicos Islands"),
    ("TF", "ATF", "French Southern Territories"),
    ("TK", "TKL", "Tokelau"),
    ("UM", "UMI", "U.S. Outlying Islands"),
    ("VG", "VGB", "British Virgin Islands"),
    ("VI", "VIR", "U.S. Virgin Islands"),
    ("WF", "WLF", "Wallis and Futuna"),
    ("YT", "MYT", "Mayotte"),
];

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use axum::http::header::CONTENT_TYPE;
    use axum::response::Redirect;
    use axum::{routing, Router};

    use super::*;
    use crate::services::test_support::{png, serve};

    struct MockTransport {
        responses: HashMap<String, FetchedResource>,
    }

    impl ScrapeTransport for MockTransport {
        fn fetch<'a>(
            &'a self,
            url: &'a str,
            _headers: &'a [(String, String)],
        ) -> Pin<Box<dyn Future<Output = Result<FetchedResource, String>> + Send + 'a>> {
            let res = self
                .responses
                .get(url)
                .cloned()
                .ok_or_else(|| format!("Mock URL not found: {url}"));
            Box::pin(async move { res })
        }

        fn fetch_image<'a>(
            &'a self,
            url: &'a str,
            _limits: DownloadLimits,
        ) -> Pin<Box<dyn Future<Output = Result<DownloadedImage, ImageDownloadError>> + Send + 'a>>
        {
            let bytes = self.responses.get(url).map(|res| res.body.clone());
            Box::pin(async move {
                Ok(DownloadedImage {
                    bytes: bytes.ok_or(ImageDownloadError::Status(404))?,
                    mime_type: "image/png",
                })
            })
        }
    }

    #[test]
    fn html_xpath_strips_scripts_templates_and_extracts_attributes() {
        let html = r#"
            <!DOCTYPE html>
            <html>
                <head>
                    <meta name="author" content="Frank Herbert">
                    <script><h1>Injected Script Heading</h1></script>
                    <template><h1>Injected Template Heading</h1></template>
                    <noscript><h1>Injected Noscript Heading</h1></noscript>
                </head>
                <body>
                    <h1>Dune</h1>
                    <div class="rating">9</div>
                    <img id="cover" src="/images/dune.jpg" />
                    <ul class="genres">
                        <li>Sci-Fi</li>
                        <li>Classic</li>
                        <li>Sci-Fi</li>
                    </ul>
                </body>
            </html>
        "#;

        let cleaned = strip_non_visible_html(html);
        let pkg = html_to_sxd_package(&cleaned);
        let doc = pkg.as_document();

        assert_eq!(
            extract_xpath_template("#//h1#", "text", &doc, None).as_deref(),
            Some("Dune")
        );
        assert_eq!(
            extract_xpath_template("#//meta[@name='author']/@content#", "text", &doc, None)
                .as_deref(),
            Some("Frank Herbert")
        );
        assert_eq!(
            extract_xpath_template(
                "Title: #//h1# by #//meta[@name='author']/@content#",
                "text",
                &doc,
                None
            )
            .as_deref(),
            Some("Title: Dune by Frank Herbert")
        );
        assert_eq!(
            extract_xpath_template("#//div[@class='rating']#", "text", &doc, None).as_deref(),
            Some("9")
        );
        assert_eq!(
            extract_xpath_template("#//ul[@class='genres']/li#", "list", &doc, None).as_deref(),
            Some(r#"["Sci-Fi","Classic"]"#)
        );
        assert_eq!(
            extract_xpath_template(
                "#//img[@id='cover']/@src#",
                "image",
                &doc,
                Some("https://books.example.com/item/123")
            )
            .as_deref(),
            Some("https://books.example.com/images/dune.jpg")
        );
    }

    fn image_field(name: &str, path: &str) -> ScraperPathSpec {
        ScraperPathSpec {
            id: name.to_string(),
            name: name.to_string(),
            path_type: "image".to_string(),
            path: path.to_string(),
            position: 0,
        }
    }

    fn data_url(png: &[u8]) -> String {
        let encoded = base64::engine::general_purpose::STANDARD.encode(png);
        format!("data:image/png;base64,{encoded}")
    }

    #[tokio::test]
    async fn images_are_downloaded_and_failures_become_warnings() {
        let router = Router::new()
            .route("/", routing::get(|| async { "<h1>Dune</h1>" }))
            // The stated types are wrong on purpose
            .route(
                "/cover",
                routing::get(|| async { ([(CONTENT_TYPE, "text/html")], png(4, 4)) }),
            )
            .route(
                "/page",
                routing::get(|| async { ([(CONTENT_TYPE, "image/png")], "<html></html>") }),
            );
        let server = serve(router).await;

        let mut def = definition("html", "#//h1#");
        def.image_path = Some("/page".to_string());
        def.data_paths = vec![
            image_field("Cover", "/cover"),
            image_field("Back", "/missing"),
            image_field("Local", "http://127.0.0.1:1/a.png"),
        ];
        let result = scrape_from(&server, "/", &def).await.unwrap();

        assert_eq!(result.name.as_deref(), Some("Dune"));
        assert_eq!(result.image_data_url, None);
        assert_eq!(result.data[0].image_data_url, Some(data_url(&png(4, 4))));
        assert_eq!(result.data[1].image_data_url, None);
        assert_eq!(result.data[2].image_data_url, None);
        assert_eq!(
            result.warnings,
            [
                format!(
                    "The image could not be downloaded: {}",
                    ImageDownloadError::NotAnImage
                ),
                "The image of \"Back\" could not be downloaded: the server answered with status 404"
                    .to_string(),
                format!(
                    "The image of \"Local\" could not be downloaded: {}",
                    FetchError::AddressNotAllowed
                ),
            ]
        );
    }

    #[tokio::test]
    async fn limits_apply_to_all_images_together() {
        let router = Router::new()
            .route("/a", routing::get(|| async { png(4, 4) }))
            .route(
                "/silent",
                routing::get(|| async { std::future::pending::<()>().await }),
            );
        let server = serve(router).await;
        let transport = LiveScrapeTransport {
            allowed_local_servers: AllowedLocalServers::parse(&server),
        };
        let found = |paths: &[&str]| ScrapeResultDto {
            data: paths
                .iter()
                .map(|path| ScrapedDatumDto {
                    label: path.to_string(),
                    datum_type: "image".to_string(),
                    value: None,
                    image_url: Some(format!("http://{server}{path}")),
                    image_data_url: None,
                    position: 0,
                })
                .collect(),
            ..Default::default()
        };
        let downloaded = |result: &ScrapeResultDto| -> Vec<bool> {
            result
                .data
                .iter()
                .map(|datum| datum.image_data_url.is_some())
                .collect()
        };

        let mut result = found(&["/a", "/a", "/a"]);
        let limits = DownloadLimits {
            max_bytes: png(4, 4).len() * 2,
            ..SCRAPE_IMAGE_LIMITS
        };
        download_images(&mut result, &transport, limits).await;
        assert_eq!(downloaded(&result), [true, true, false]);

        let mut result = found(&["/a", "/silent", "/a"]);
        let limits = DownloadLimits {
            // Long enough for the first image on a busy computer
            timeout: Duration::from_secs(5),
            ..SCRAPE_IMAGE_LIMITS
        };
        download_images(&mut result, &transport, limits).await;
        assert_eq!(downloaded(&result), [true, false, false]);
        assert_eq!(result.warnings.len(), 2);
    }

    #[tokio::test]
    async fn no_image_download_starts_when_a_shared_limit_is_used_up() {
        // The mock ignores the limits: it answers every download that starts
        let address = "https://example.com/a.png";
        let resource = FetchedResource {
            final_url: address.to_string(),
            status: 200,
            content_type: None,
            body: png(4, 4),
        };
        let transport = MockTransport {
            responses: HashMap::from([(address.to_string(), resource)]),
        };
        let no_time = DownloadLimits {
            timeout: Duration::ZERO,
            ..SCRAPE_IMAGE_LIMITS
        };
        let one_image = DownloadLimits {
            max_bytes: png(4, 4).len(),
            ..SCRAPE_IMAGE_LIMITS
        };
        for (limits, main_image, error) in [
            (no_time, None, FetchError::TimedOut),
            (one_image, Some(data_url(&png(4, 4))), FetchError::TooLarge),
        ] {
            let mut result = ScrapeResultDto {
                image: Some(address.to_string()),
                data: vec![ScrapedDatumDto {
                    label: "Cover".to_string(),
                    datum_type: "image".to_string(),
                    value: None,
                    image_url: Some(address.to_string()),
                    image_data_url: None,
                    position: 0,
                }],
                ..Default::default()
            };
            download_images(&mut result, &transport, limits).await;
            assert_eq!(result.image_data_url, main_image, "{error}");
            assert_eq!(result.data[0].image_data_url, None, "{error}");
            assert_eq!(
                result.warnings.last(),
                Some(&format!(
                    "The image of \"Cover\" could not be downloaded: {error}"
                ))
            );
        }
    }

    #[tokio::test]
    async fn nothing_is_scraped_when_no_field_is_chosen() {
        let page = "<h1>Dune</h1><b>10</b>";
        let server = serve(Router::new().route("/", routing::get(move || async move { page })));
        let server = server.await;
        let mut def = definition("html", "#//h1#");
        def.scraper_type = "wish".to_string();
        def.image_path = Some("/missing.png".to_string());
        def.price_path = Some("#//b#".to_string());
        def.data_paths = vec![image_field("Cover", "/missing.png")];

        let url = format!("http://{server}/");
        let opts = ScrapeExecutionOptions {
            scrap_name: false,
            scrap_image: false,
            scrap_price: false,
            data_path_ids: Some(HashSet::new()),
            ..options(ScrapeSource::Url(url.clone()))
        };
        let transport = LiveScrapeTransport {
            allowed_local_servers: AllowedLocalServers::parse(&server),
        };
        assert_eq!(
            execute_scrape(&def, &opts, &transport).await,
            Ok(ScrapeResultDto {
                scraped_url: Some(url),
                ..Default::default()
            })
        );
    }

    #[tokio::test]
    async fn the_answer_has_the_typed_address_and_links_use_the_final_one() {
        let router = Router::new()
            .route(
                "/old",
                routing::get(|| async { Redirect::permanent("/new/") }),
            )
            .route("/new/", routing::get(|| async { "<h1>Dune</h1>" }));
        let server = serve(router).await;

        let mut def = definition("html", "#//h1#");
        def.image_path = Some("cover.png".to_string());
        let result = scrape_from(&server, "/old", &def).await.unwrap();
        assert_eq!(result.scraped_url, Some(format!("http://{server}/old")));
        assert_eq!(result.image, Some(format!("http://{server}/new/cover.png")));
    }

    #[test]
    fn only_web_addresses_are_resolved() {
        let page = Some("https://a.b/books/1?x=y");
        for (address, page, expected) in [
            ("/c.png", page, Some("https://a.b/c.png")),
            ("c.png?w=1", page, Some("https://a.b/books/c.png?w=1")),
            ("//c.d/e", page, Some("https://c.d/e")),
            ("http://c.d/e", None, Some("http://c.d/e")),
            ("c.png", None, None),
            ("//c.d/e", None, None),
            ("javascript:alert(1)", page, None),
            ("javascript://c.d/%0Aalert(1)", page, None),
            ("data:image/png;base64,AAAA", page, None),
        ] {
            let resolved = guess_host(Some(address), page);
            assert_eq!(resolved.as_deref(), expected, "{address}");
        }
    }

    #[test]
    fn whitespace_of_elements_is_collapsed() {
        let html = "<div title=' a  b '> The\n\t<b>Left  Hand</b> of\u{a0} Darkness\r\n </div>";
        let package = html_to_sxd_package(html);
        let doc = package.as_document();
        for (path, datum_type, expected) in [
            ("#//div#", "text", "The Left Hand of\u{a0} Darkness"),
            ("#//div#", "textarea", "The Left Hand of\u{a0} Darkness"),
            ("#//b/text()#", "text", "Left Hand"),
            ("#//div/@title#", "text", "a  b"),
        ] {
            let value = extract_xpath_template(path, datum_type, &doc, None);
            assert_eq!(value.as_deref(), Some(expected), "{path}");
        }
    }

    fn definition(content_type: &str, name_path: &str) -> ScraperDefinition {
        ScraperDefinition {
            scraper_type: "item".to_string(),
            content_type: content_type.to_string(),
            name_path: Some(name_path.to_string()),
            image_path: None,
            price_path: None,
            headers: vec![],
            data_paths: vec![],
        }
    }

    fn options(source: ScrapeSource) -> ScrapeExecutionOptions {
        ScrapeExecutionOptions {
            source,
            scrap_name: true,
            scrap_image: true,
            scrap_price: true,
            data_path_ids: None,
            download_image: true,
        }
    }

    /// Scrapes `path` from a local server.
    async fn scrape_from(
        server: &str,
        path: &str,
        def: &ScraperDefinition,
    ) -> Result<ScrapeResultDto, String> {
        let transport = LiveScrapeTransport {
            allowed_local_servers: AllowedLocalServers::parse(server),
        };
        let source = ScrapeSource::Url(format!("http://{server}{path}"));
        execute_scrape(def, &options(source), &transport).await
    }

    #[tokio::test]
    async fn pages_are_decoded_and_json_must_be_utf_8() {
        let latin_2 = "text/html; charset=iso-8859-2";
        let router = Router::new()
            .route(
                "/header",
                routing::get(move || async move {
                    ([(CONTENT_TYPE, latin_2)], &b"<h1>\xB1\xE6</h1>"[..])
                }),
            )
            .route(
                "/invalid",
                routing::get(|| async { &b"<meta charset=utf-8><h1>a\xFF</h1>"[..] }),
            )
            .route(
                "/json",
                routing::get(|| async { "{\"name\": \"\u{105}\"}" }),
            )
            .route(
                "/latin-json",
                routing::get(move || async move {
                    ([(CONTENT_TYPE, latin_2)], &b"{\"name\": \"\xB1\"}"[..])
                }),
            );
        let server = serve(router).await;

        let html = definition("html", "#//h1#");
        for (path, name) in [("/header", "ąć"), ("/invalid", "a\u{fffd}")] {
            let result = scrape_from(&server, path, &html).await.unwrap();
            assert_eq!(result.name.as_deref(), Some(name), "{path}");
        }
        let file = ScrapeSource::File(b"<meta charset=windows-1250><h1>\xB9</h1>".to_vec());
        let result = execute_scrape(&html, &options(file), &LiveScrapeTransport::default()).await;
        assert_eq!(result.unwrap().name.as_deref(), Some("ą"));

        let json = definition("json", "#name#");
        let result = scrape_from(&server, "/json", &json).await.unwrap();
        assert_eq!(result.name.as_deref(), Some("ą"));
        assert_eq!(
            scrape_from(&server, "/latin-json", &json).await,
            Err("Invalid JSON response: the text is not valid UTF-8".to_string())
        );
    }

    #[test]
    fn jmespath_extracts_nested_fields_and_arrays() {
        let json: serde_json::Value = serde_json::json!({
            "book": {
                "title": "Neuromancer",
                "author": "William Gibson",
                "tags": ["Cyberpunk", "Sci-Fi"],
                "price": "19,99 €",
                "country": "USA"
            }
        });
        let var = jmespath::Variable::try_from(json).unwrap();

        assert_eq!(
            extract_jmespath_template("#book.title#", "text", &var, None).as_deref(),
            Some("Neuromancer")
        );
        assert_eq!(
            extract_jmespath_template("#book.title# - #book.author#", "text", &var, None)
                .as_deref(),
            Some("Neuromancer - William Gibson")
        );
        assert_eq!(
            extract_jmespath_template("#book.tags#", "list", &var, None).as_deref(),
            Some(r#"["Cyberpunk","Sci-Fi"]"#)
        );
        assert_eq!(
            extract_jmespath_template("#book.price#", "price", &var, None).as_deref(),
            Some("19.99")
        );
        assert_eq!(
            extract_jmespath_template("#book.country#", "country", &var, None).as_deref(),
            Some("US")
        );
    }

    #[test]
    fn country_matching_supports_alpha2_alpha3_and_names() {
        assert_eq!(match_country_code("fr").as_deref(), Some("FR"));
        assert_eq!(match_country_code("JPN").as_deref(), Some("JP"));
        assert_eq!(match_country_code("Germany").as_deref(), Some("DE"));
        assert_eq!(match_country_code("united kingdom").as_deref(), Some("GB"));
        assert_eq!(match_country_code("Unknownland"), None);
    }

    #[test]
    fn all_country_codes_are_known() {
        let alpha_2: HashSet<_> = COUNTRIES.iter().map(|(code, _, _)| code).collect();
        let alpha_3: HashSet<_> = COUNTRIES.iter().map(|(_, code, _)| code).collect();
        assert_eq!(
            (COUNTRIES.len(), alpha_2.len(), alpha_3.len()),
            (249, 249, 249)
        );

        for (text, code) in [
            ("gl", "GL"),
            ("FRO", "FO"),
            ("Réunion", "RE"),
            ("St. Pierre & Miquelon", "PM"),
            ("Saint Pierre and Miquelon", "PM"),
            ("Trinidad & Tobago", "TT"),
        ] {
            assert_eq!(match_country_code(text).as_deref(), Some(code), "{text}");
        }
    }

    #[test]
    fn price_normalization_handles_european_and_us_formats() {
        assert_eq!(normalize_price("$1,234.50").as_deref(), Some("1234.50"));
        assert_eq!(normalize_price("19,99 €").as_deref(), Some("19.99"));
        assert_eq!(normalize_price("42").as_deref(), Some("42"));
        assert_eq!(normalize_price("free"), None);
    }

    #[tokio::test]
    async fn injectable_transport_scrapes_live_html_country_and_image() {
        let mut responses = HashMap::new();
        responses.insert(
            "https://example.org/books/42".to_string(),
            FetchedResource {
                final_url: "https://example.org/books/42".to_string(),
                status: 200,
                content_type: Some("text/html; charset=utf-8".to_string()),
                body: br#"<html><body><h1>Le Petit Prince</h1><img class="cover" src="/covers/42.png"/><span class="origin">France</span><a class="ref" href="/info/42">More</a></body></html>"#.to_vec(),
            },
        );
        responses.insert(
            "https://example.org/covers/42.png".to_string(),
            FetchedResource {
                final_url: "https://example.org/covers/42.png".to_string(),
                status: 200,
                content_type: Some("image/png".to_string()),
                body: vec![137, 80, 78, 71],
            },
        );
        let transport = MockTransport { responses };

        let def = ScraperDefinition {
            scraper_type: "item".to_string(),
            content_type: "html".to_string(),
            name_path: Some("#//h1#".to_string()),
            image_path: Some("#//img[@class='cover']/@src#".to_string()),
            price_path: None,
            headers: vec![],
            data_paths: vec![
                ScraperPathSpec {
                    id: "p1".to_string(),
                    name: "Country".to_string(),
                    path_type: "country".to_string(),
                    path: "#//span[@class='origin']#".to_string(),
                    position: 0,
                },
                ScraperPathSpec {
                    id: "p2".to_string(),
                    name: "Reference".to_string(),
                    path_type: "link".to_string(),
                    path: "#//a[@class='ref']/@href#".to_string(),
                    position: 1,
                },
            ],
        };

        let opts = ScrapeExecutionOptions {
            source: ScrapeSource::Url("https://example.org/books/42".to_string()),
            scrap_name: true,
            scrap_image: true,
            scrap_price: false,
            data_path_ids: None,
            download_image: true,
        };

        let result = execute_scrape(&def, &opts, &transport).await.unwrap();
        assert_eq!(result.name.as_deref(), Some("Le Petit Prince"));
        assert_eq!(
            result.image.as_deref(),
            Some("https://example.org/covers/42.png")
        );
        assert!(result
            .image_data_url
            .as_deref()
            .is_some_and(|s| s.starts_with("data:image/png;base64,")));
        assert_eq!(result.data.len(), 2);
        assert_eq!(result.data[0].label, "Country");
        assert_eq!(result.data[0].value.as_deref(), Some("FR"));
        assert_eq!(result.data[1].label, "Reference");
        assert_eq!(
            result.data[1].value.as_deref(),
            Some("https://example.org/info/42")
        );
    }
}
