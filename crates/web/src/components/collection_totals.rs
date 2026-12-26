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

/// Numbers for the head of a page.
pub fn view_count_facts(counts: &[(Counted, i64)], formats: &Formats) -> Html {
    html! {
        <span class="facts" data-testid="collection-counters">
            { for counts.iter().map(|(counted, count)| {
                html! { <span>{ formats.count(*counted, *count) }</span> }
            }) }
        </span>
    }
}

fn amounts(total: &PriceTotalDto, formats: &Formats) -> String {
    let amounts: Vec<String> = total
        .amounts
        .iter()
        .map(|amount| formats.price(&amount.value, amount.currency.as_deref()))
        .collect();
    amounts.join(" + ")
}

/// Totals of the price fields for the head of a page.
pub fn view_price_facts(prices: &[PriceTotalDto], formats: &Formats) -> Html {
    html! {
        <span class="facts" data-testid="price-totals">
            { for prices.iter().map(|total| html! {
                <span class="total">
                    <span class="total-label">{ &total.label }</span>
                    { " " }
                    <span class="total-value">{ amounts(total, formats) }</span>
                </span>
            }) }
        </span>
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
                    html! {
                        <div class="datum-row">
                            <div class="datum-label">{ &total.label }</div>
                            <div class="datum-value">{ amounts(total, &formats) }</div>
                        </div>
                    }
                }) }
            </div>
        </div>
    }
}
