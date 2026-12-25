use koillection_shared::{CollectionCountersDto, CollectionDto, PriceTotalDto};
use yew::prelude::*;

use crate::formats::{use_formats, Formats};
use crate::i18n::Counted;

/// The numbers in the header of a page, with nested entries.
pub fn view_counters(counters: &CollectionCountersDto, formats: &Formats) -> Html {
    html! {
        <div class="entity-card-meta" data-testid="collection-counters">
            <span>{ formats.count(Counted::Items, counters.items) }</span>
            <span>{ formats.count(Counted::Collections, counters.collections) }</span>
        </div>
    }
}

/// The number of items on the card of a collection, unless it is switched off.
pub fn view_card_counter(collection: &CollectionDto, show: bool, formats: &Formats) -> Html {
    match collection.counters.filter(|_| show) {
        Some(counters) => html! { <span>{ formats.count(Counted::Items, counters.items) }</span> },
        None => Html::default(),
    }
}

#[derive(Properties, PartialEq)]
pub struct PriceTotalsProps {
    pub prices: Vec<PriceTotalDto>,
}

#[function_component(PriceTotals)]
pub fn price_totals(props: &PriceTotalsProps) -> Html {
    let formats = use_formats();
    if props.prices.is_empty() {
        return Html::default();
    }
    html! {
        <div class="card datum-list-card" data-testid="price-totals">
            <h3 style="margin-bottom: 0.75rem;">{"Price Totals"}</h3>
            <div class="datum-list">
                { for props.prices.iter().map(|total| {
                    let amounts: Vec<String> = total
                        .amounts
                        .iter()
                        .map(|amount| formats.price(&amount.value, amount.currency.as_deref()))
                        .collect();
                    html! {
                        <div class="datum-row">
                            <div class="datum-label">{ &total.label }</div>
                            <div class="datum-value">{ amounts.join(" + ") }</div>
                        </div>
                    }
                }) }
            </div>
        </div>
    }
}
