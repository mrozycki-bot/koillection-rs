use yew::prelude::*;

use crate::components::form_state::unlisted_option;
use crate::formats::use_formats;

#[derive(Properties, PartialEq)]
pub struct CountrySelectProps {
    /// The code of the country, or an empty text.
    pub value: AttrValue,
    pub test_id: AttrValue,
    /// Only if no `<label>` belongs to it.
    #[prop_or_default]
    pub label: Option<AttrValue>,
    pub onchange: Callback<Event>,
    /// What the entry without a country is called.
    #[prop_or(AttrValue::Static("None"))]
    pub empty_label: AttrValue,
}

/// List of all countries by name. A stored code that is not a country stays selected.
#[function_component(CountrySelect)]
pub fn country_select(props: &CountrySelectProps) -> Html {
    let formats = use_formats();
    let countries = use_memo(formats, |formats| formats.countries());
    let value = props.value.as_str();

    html! {
        <select
            aria-label={props.label.clone()}
            data-testid={props.test_id.clone()}
            onchange={props.onchange.clone()}
        >
            <option value="" selected={value.is_empty()}>{ &props.empty_label }</option>
            { unlisted_option(value, countries.iter().map(|(code, _)| *code), value) }
            { for countries.iter().map(|(code, name)| html! {
                <option value={*code} selected={value == *code}>{ name }</option>
            }) }
        </select>
    }
}
