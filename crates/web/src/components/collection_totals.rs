use koillection_shared::PriceTotalDto;
use yew::prelude::*;

use crate::formats::Formats;
use crate::i18n::Counted;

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
