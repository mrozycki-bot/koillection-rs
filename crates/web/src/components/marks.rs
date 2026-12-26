//! Small marks inside lists and pages: chips, stars, visibility, states and progress.

use yew::prelude::*;

use super::icon::Icon;

#[derive(Properties, PartialEq)]
pub struct ChipProps {
    pub children: Html,
    /// Colour of the dot, for tags with a category.
    #[prop_or_default]
    pub dot: Option<AttrValue>,
    /// Adds a button that removes the entry.
    #[prop_or_default]
    pub on_remove: Option<Callback<()>>,
    /// Name of the entry, for the label of the remove button.
    #[prop_or_default]
    pub name: AttrValue,
}

#[function_component(Chip)]
pub fn chip(props: &ChipProps) -> Html {
    html! {
        <span class="chip">
            if let Some(ref colour) = props.dot {
                <i style={format!("background: {colour}")} />
            }
            { props.children.clone() }
            if let Some(ref on_remove) = props.on_remove {
                <button
                    type="button"
                    aria-label={format!("Remove {}", props.name)}
                    onclick={on_remove.reform(|_: MouseEvent| ())}
                >
                    { Html::from(Icon::Close) }
                </button>
            }
        </span>
    }
}

/// Width of the filled part in percent.
fn percent(value: f64, max: f64) -> f64 {
    if max > 0.0 {
        (value / max * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    }
}

/// A rating from 0 to 10, drawn as five stars.
pub fn view_stars(score: u8) -> Html {
    html! {
        <span class="stars" role="img" aria-label={format!("{score} of 10")}>
            <span style={format!("width: {}%", percent(f64::from(score), 10.0))} />
        </span>
    }
}

fn visibility_mark(visibility: &str) -> (Icon, &'static str) {
    match visibility {
        "public" => (Icon::Public, "Public"),
        "internal" => (Icon::Users, "Internal"),
        // An unknown value must not look as if everybody could see the entry.
        _ => (Icon::Lock, "Private"),
    }
}

pub fn visibility_name(visibility: &str) -> &'static str {
    visibility_mark(visibility).1
}

/// Who can see an entry, as an icon with a word.
pub fn view_visibility(visibility: &str) -> Html {
    let (icon, name) = visibility_mark(visibility);
    html! { <span class="vis">{ icon }{ name }</span> }
}

/// Like [`view_visibility`] for grids: public entries, the usual case, have no mark, and the others
/// show only the icon.
pub fn view_visibility_icon(visibility: &str) -> Html {
    let (icon, name) = visibility_mark(visibility);
    if icon == Icon::Public {
        return Html::default();
    }
    html! { <span class="vis" title={name}>{ icon }<span class="sr">{ name }</span></span> }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Ok,
    Waiting,
    Bad,
}

/// A state as an icon with a word, so that it does not depend on colour.
pub fn view_status(kind: StatusKind, label: &str) -> Html {
    let (class, icon) = match kind {
        StatusKind::Ok => ("ok", Icon::Check),
        StatusKind::Waiting => ("wait", Icon::Info),
        StatusKind::Bad => ("bad", Icon::Warning),
    };
    html! { <span class={classes!("st", class)}>{ icon }{ label.to_string() }</span> }
}

/// A bar that is filled up to `value` of `max`. `label` says what it measures; the numbers belong
/// into the text next to it.
pub fn view_progress(label: &'static str, value: f64, max: f64) -> Html {
    let percent = percent(value, max);
    html! {
        <div
            class="meter"
            role="progressbar"
            aria-label={label}
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={format!("{percent:.0}")}
        >
            <i style={format!("width: {percent}%")} />
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_stays_within_the_bar() {
        assert_eq!(percent(7.0, 10.0), 70.0);
        assert_eq!(percent(12.0, 10.0), 100.0);
        assert_eq!(percent(-1.0, 10.0), 0.0);
        assert_eq!(percent(3.0, 0.0), 0.0);
    }

    #[test]
    fn unknown_visibility_counts_as_private() {
        assert_eq!(visibility_mark("public").1, "Public");
        assert_eq!(visibility_mark("internal").1, "Internal");
        assert_eq!(visibility_mark("private").1, "Private");
        assert_eq!(visibility_mark("").1, "Private");
    }
}
