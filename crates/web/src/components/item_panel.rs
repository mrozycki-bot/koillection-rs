use gloo_timers::future::TimeoutFuture;
use koillection_shared::{DatumDto, Feature, TagDto};
use yew::prelude::*;

use super::button::{Button, ButtonKind, LinkButton};
use super::entry_grid::view_cover;
use super::entry_table::EntryRow;
use super::features::use_feature;
use super::field_list::FieldList;
use super::form_state::LoadState;
use super::page_task::spawn_page_task;
use super::states::{Message, MessageKind};
use super::tag_chips::TagChips;
use crate::api;

/// Someone who walks through the rows with the keyboard does not need the details of each.
const PAUSE_MS: u32 = 250;

type Details = (Vec<DatumDto>, Vec<TagDto>);

#[derive(Properties, PartialEq)]
pub struct ItemPanelProps {
    pub row: EntryRow,
    /// Asks who gets an item.
    pub on_lend: Callback<EntryRow>,
}

/// The selected item next to a list.
#[function_component(ItemPanel)]
pub fn item_panel(props: &ItemPanelProps) -> Html {
    let row = &props.row;
    let show_tags = use_feature(Feature::Tags);
    let show_loans = use_feature(Feature::Loans);
    // With the item that they belong to
    let details = use_state(|| None::<(String, LoadState<Details>)>);
    let attempt = use_state(|| 0u32);
    {
        let details = details.clone();
        use_effect_with(
            (row.id.clone(), show_tags, *attempt),
            move |(id, show_tags, _)| {
                let (id, show_tags) = (id.clone(), *show_tags);
                spawn_page_task(async move {
                    TimeoutFuture::new(PAUSE_MS).await;
                    let result = fetch_details(&id, show_tags).await;
                    details.set(Some((id, result.into())));
                })
            },
        );
    }

    let view_details = || match &*details {
        Some((id, LoadState::Ready(found))) if *id == row.id => html! {
            <>
                <FieldList data={found.0.clone()} in_panel=true />
                <TagChips tags={found.1.clone()} test_id="item-panel-tags" />
            </>
        },
        Some((id, LoadState::Failed(err))) if *id == row.id => html! {
            <Message kind={MessageKind::Error}>
                <p>{ format!("The details could not be loaded: {err}") }</p>
                <Button
                    small=true
                    onclick={Callback::from(move |_: MouseEvent| attempt.set(*attempt + 1))}
                >
                    {"Try again"}
                </Button>
            </Message>
        },
        _ => html! { <span class="sr">{"Loading details..."}</span> },
    };

    html! {
        <aside class="panel" aria-label="Selected item" data-testid="item-panel">
            { view_cover(row.image.as_deref(), &row.name, None) }
            <h3 aria-live="polite">{ &row.name }</h3>
            <div class="act">
                <LinkButton to={row.route.clone()} kind={ButtonKind::Main} small=true>
                    {"Open"}
                </LinkButton>
                <LinkButton to={row.edit_route.clone()} small=true>{"Edit"}</LinkButton>
                if show_loans {
                    <Button
                        small=true
                        onclick={
                            let row = row.clone();
                            props.on_lend.reform(move |_: MouseEvent| row.clone())
                        }
                    >
                        {"Lend"}
                    </Button>
                }
            </div>
            { view_details() }
        </aside>
    }
}

async fn fetch_details(id: &str, show_tags: bool) -> Result<Details, String> {
    let data = api::fetch_item_data(id).await?;
    let tags = if show_tags {
        api::fetch_item_tags(id).await?
    } else {
        Vec::new()
    };
    Ok((data, tags))
}
