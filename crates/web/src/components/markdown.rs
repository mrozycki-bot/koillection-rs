use pulldown_cmark::{Event, HeadingLevel, LinkType, Options, Parser, Tag, TextMergeStream};
use yew::prelude::*;

use crate::logic::markdown::{safe_url, split_urls, TextPart};

/// Deeper elements are shown without their formatting. Thousands of nested quotes would otherwise
/// overflow the stack while Yew draws them. Legacy PHP has the same limit.
const MAX_NESTING: usize = 20;

#[derive(Properties, PartialEq)]
pub struct MarkdownProps {
    pub text: AttrValue,
}

/// Shows Markdown. The text can come from another user: HTML in it is shown as text, and images
/// only as links, because loading them would tell their server who visits the page.
#[function_component(Markdown)]
pub fn markdown(props: &MarkdownProps) -> Html {
    html! { <div class="markdown">{ for render(&props.text) }</div> }
}

/// An element whose end was not reached yet.
struct Open<'a> {
    /// `None` for an element without formatting of its own.
    tag: Option<Tag<'a>>,
    children: Vec<Html>,
    in_link: bool,
}

fn render(text: &str) -> Vec<Html> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut parents: Vec<Open> = Vec::new();
    let mut current = Open {
        tag: None,
        children: Vec::new(),
        in_link: false,
    };
    for event in TextMergeStream::new(Parser::new_ext(text, options)) {
        match event {
            Event::Start(tag) => {
                let is_link = matches!(tag, Tag::Link { .. } | Tag::Image { .. });
                let open = Open {
                    in_link: current.in_link || is_link,
                    tag: (parents.len() < MAX_NESTING).then_some(tag),
                    children: Vec::new(),
                };
                parents.push(std::mem::replace(&mut current, open));
            }
            Event::End(_) => {
                if let Some(parent) = parents.pop() {
                    let closed = std::mem::replace(&mut current, parent);
                    match closed.tag {
                        Some(tag) => current
                            .children
                            .push(element(tag, closed.children, &current)),
                        None => current.children.extend(closed.children),
                    }
                }
            }
            Event::Text(text) => {
                let is_code = matches!(current.tag, Some(Tag::CodeBlock(_)));
                if is_code || current.in_link {
                    current.children.push(html! { text });
                } else {
                    current
                        .children
                        .extend(split_urls(&text).into_iter().map(|part| match part {
                            TextPart::Text(text) => html! { text },
                            TextPart::Url(url) => link(url, html! { url }),
                        }));
                }
            }
            Event::Code(code) => current
                .children
                .push(html! { <code>{ code.to_string() }</code> }),
            Event::SoftBreak | Event::HardBreak => current.children.push(html! { <br /> }),
            Event::Rule => current.children.push(html! { <hr /> }),
            Event::TaskListMarker(checked) => current
                .children
                .push(html! { <input type="checkbox" disabled=true {checked} /> }),
            // The others belong to options that are switched off
            Event::Html(text)
            | Event::InlineHtml(text)
            | Event::InlineMath(text)
            | Event::DisplayMath(text)
            | Event::FootnoteReference(text) => current.children.push(html! { text }),
        }
    }
    current.children
}

fn link(href: &str, content: Html) -> Html {
    html! {
        <a href={href.to_string()} target="_blank" rel="noopener noreferrer">{ content }</a>
    }
}

fn element(tag: Tag, children: Vec<Html>, parent: &Open) -> Html {
    let has_children = !children.is_empty();
    let content = html! { <>{ for children }</> };
    match tag {
        Tag::Paragraph => html! { <p>{ content }</p> },
        // The page has headings of its own above these
        Tag::Heading { level, .. } => match level {
            HeadingLevel::H1 => html! { <h3>{ content }</h3> },
            HeadingLevel::H2 => html! { <h4>{ content }</h4> },
            HeadingLevel::H3 => html! { <h5>{ content }</h5> },
            _ => html! { <h6>{ content }</h6> },
        },
        Tag::BlockQuote(_) => html! { <blockquote>{ content }</blockquote> },
        Tag::CodeBlock(_) => html! { <pre><code>{ content }</code></pre> },
        Tag::HtmlBlock => html! { <p class="markdown-source">{ content }</p> },
        Tag::List(None) => html! { <ul>{ content }</ul> },
        Tag::List(Some(start)) => html! { <ol start={start.to_string()}>{ content }</ol> },
        Tag::Item => html! { <li>{ content }</li> },
        Tag::Table(_) => html! { <table class="data-table">{ content }</table> },
        Tag::TableHead => html! { <thead><tr>{ content }</tr></thead> },
        Tag::TableRow => html! { <tr>{ content }</tr> },
        Tag::TableCell if matches!(parent.tag, Some(Tag::TableHead)) => {
            html! { <th>{ content }</th> }
        }
        Tag::TableCell => html! { <td>{ content }</td> },
        Tag::Emphasis => html! { <em>{ content }</em> },
        Tag::Strong => html! { <strong>{ content }</strong> },
        Tag::Strikethrough => html! { <del>{ content }</del> },
        Tag::Link {
            link_type,
            dest_url,
            ..
        } => {
            let url = match link_type {
                LinkType::Email => format!("mailto:{dest_url}"),
                _ => dest_url.to_string(),
            };
            match safe_url(&url) {
                Some(url) if !parent.in_link => link(url, content),
                _ => content,
            }
        }
        Tag::Image { dest_url, .. } => {
            let text = if has_children {
                content
            } else {
                html! { dest_url.to_string() }
            };
            match safe_url(&dest_url) {
                Some(url) if !parent.in_link => link(url, text),
                _ => text,
            }
        }
        // These belong to options that are switched off
        Tag::FootnoteDefinition(_)
        | Tag::DefinitionList
        | Tag::DefinitionListTitle
        | Tag::DefinitionListDefinition
        | Tag::Superscript
        | Tag::Subscript
        | Tag::MetadataBlock(_) => content,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yew::virtual_dom::VNode;

    /// The nodes as HTML. Text is marked with `[]`, so that it cannot be mistaken for a tag.
    fn view(nodes: &[Html]) -> String {
        nodes.iter().map(view_node).collect()
    }

    fn view_node(node: &Html) -> String {
        match node {
            VNode::VText(text) => format!("[{}]", text.text),
            VNode::VList(list) => list.iter().map(view_node).collect(),
            VNode::VTag(tag) => {
                let href = tag.attributes.iter().find(|(name, _)| *name == "href");
                let href = href.map(|(_, url)| format!(" {url}")).unwrap_or_default();
                let children = tag.children().map(view_node).unwrap_or_default();
                format!("<{}{href}>{children}</{0}>", tag.tag())
            }
            _ => panic!("unexpected node"),
        }
    }

    fn markdown(text: &str) -> String {
        view(&render(text))
    }

    #[test]
    fn text_formatting() {
        assert_eq!(
            markdown("**a** *b* `<c>` ~~d~~\ne"),
            "<p><strong>[a]</strong>[ ]<em>[b]</em>[ ]<code>[<c>]</code>[ ]<del>[d]</del><br></br>[e]</p>"
        );
        assert_eq!(markdown("# a\n### b"), "<h3>[a]</h3><h5>[b]</h5>");
        assert_eq!(markdown("```\n<a>\n```"), "<pre><code>[<a>\n]</code></pre>");
        assert_eq!(
            markdown("> a\n\n---"),
            "<blockquote><p>[a]</p></blockquote><hr></hr>"
        );
    }

    #[test]
    fn lists_and_tables() {
        assert_eq!(
            markdown("3. a\n4. b\n   - c"),
            "<ol><li>[a]</li><li>[b]<ul><li>[c]</li></ul></li></ol>"
        );
        assert_eq!(
            markdown("|a|\n|-|\n|b|"),
            "<table><thead><tr><th>[a]</th></tr></thead><tr><td>[b]</td></tr></table>"
        );
        assert_eq!(markdown("- [x] a"), "<ul><li><input></input>[a]</li></ul>");
    }

    #[test]
    fn html_stays_text() {
        assert_eq!(
            markdown("<script>alert(1)</script>"),
            "<p>[<script>alert(1)</script>]</p>"
        );
        assert_eq!(
            markdown("a <img src=x onerror=alert(1)>"),
            "<p>[a ][<img src=x onerror=alert(1)>]</p>"
        );
    }

    #[test]
    fn links() {
        assert_eq!(
            markdown("[a](https://b.example) <c@d.example> https://e.example."),
            "<p><a https://b.example>[a]</a>[ ]<a mailto:c@d.example>[c@d.example]</a>[ ]\
             <a https://e.example>[https://e.example]</a>[.]</p>"
        );
    }

    #[test]
    fn unsafe_links_are_only_text() {
        for text in [
            "[a](javascript:alert(1))",
            "[a](JaVaScRiPt:alert(1))",
            "[a](java&#115;cript:alert(1))",
            "[a](java&Tab;script:alert(1))",
            "[a](&#1;javascript:alert(1))",
            "[a](<java\tscript:alert(1)>)",
            "[a][b]\n\n[b]: javascript:alert(1)",
            "![a](javascript:alert(1))",
            "![a](data:image/svg+xml,x)",
        ] {
            assert_eq!(markdown(text), "<p>[a]</p>", "{text}");
        }
        assert!(!markdown("<javascript:alert(1)>").contains("<a"));
    }

    #[test]
    fn images_are_links() {
        assert_eq!(
            markdown("![a](https://b.example/c.png)"),
            "<p><a https://b.example/c.png>[a]</a></p>"
        );
        assert_eq!(
            markdown("[![](/c.png)](https://b.example)"),
            "<p><a https://b.example>[/c.png]</a></p>"
        );
    }

    #[test]
    fn deep_nesting_is_cut() {
        let quotes = markdown(&(">".repeat(20_000) + "a"));
        assert!(quotes.contains("[a]"));
        assert_eq!(quotes.matches("<blockquote>").count(), MAX_NESTING);

        let emphasis = markdown(&("*a ".repeat(5_000) + &" a*".repeat(5_000)));
        assert_eq!(emphasis.matches('a').count(), 10_000);
        assert_eq!(emphasis.matches("<em>").count(), MAX_NESTING - 1);
    }
}
