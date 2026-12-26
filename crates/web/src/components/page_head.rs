use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct PageHeadProps {
    pub title: AttrValue,
    #[prop_or_default]
    pub title_test_id: Option<AttrValue>,
    /// A round picture next to the title, from `view_cover`.
    #[prop_or_default]
    pub cover: Option<Html>,
    /// Short facts below the title, such as the number of entries.
    #[prop_or_default]
    pub facts: Vec<Html>,
    /// A sentence that explains the page.
    #[prop_or_default]
    pub lead: Option<AttrValue>,
    /// Buttons, then menus. A [`NameFilter`](super::name_filter::NameFilter) goes last.
    #[prop_or_default]
    pub children: Html,
}

/// Title of a page with everything that belongs to the whole page.
#[function_component(PageHead)]
pub fn page_head(props: &PageHeadProps) -> Html {
    html! {
        <>
            <div class="head">
                if let Some(ref cover) = props.cover {
                    { cover.clone() }
                }
                <div>
                    <h1 data-testid={props.title_test_id.clone()}>{ &props.title }</h1>
                    if !props.facts.is_empty() {
                        <p class="facts">
                            { for props.facts.iter().map(|fact| html! { <span>{ fact.clone() }</span> }) }
                        </p>
                    }
                    if let Some(ref lead) = props.lead {
                        <p class="lead">{ lead }</p>
                    }
                </div>
            </div>
            if props.children != Html::default() {
                <div class="act head-act">{ props.children.clone() }</div>
            }
        </>
    }
}

#[derive(Properties, PartialEq)]
pub struct SectionHeadProps {
    pub title: AttrValue,
    /// Controls of the section, at its right edge.
    #[prop_or_default]
    pub children: Html,
}

#[function_component(SectionHead)]
pub fn section_head(props: &SectionHeadProps) -> Html {
    html! {
        <div class="sh">
            <h2>{ &props.title }</h2>
            { props.children.clone() }
        </div>
    }
}
