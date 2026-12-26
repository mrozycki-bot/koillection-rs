use koillection_shared::Feature;
use yew::prelude::*;

use super::features::use_feature;
use super::tabs::{Tab, Tabs};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct ListsTabsProps {
    pub current: Route,
}

/// Leads between the pages that share the menu entry "Templates and lists".
#[function_component(ListsTabs)]
pub fn lists_tabs(props: &ListsTabsProps) -> Html {
    let mut tabs = Vec::new();
    if use_feature(Feature::Templates) {
        tabs.extend([
            Tab {
                to: Route::Templates,
                label: "Templates",
                test_id: "nav-templates",
            },
            Tab {
                to: Route::ChoiceLists,
                label: "Choice lists",
                test_id: "nav-choice-lists",
            },
        ]);
    }
    if use_feature(Feature::Scraping) {
        tabs.push(Tab {
            to: Route::Scrapers,
            label: "Scrapers",
            test_id: "nav-scrapers",
        });
    }
    html! { <Tabs label="Templates and lists" {tabs} current={props.current.clone()} /> }
}
