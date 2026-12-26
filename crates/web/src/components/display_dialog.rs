use koillection_shared::{DisplayConfigurationPatch, ReservedLabel};
use yew::prelude::*;

use super::button::{Button, ButtonKind};
use super::dialog::Dialog;
use super::field::{Checkbox, SelectField, TextField};
use super::form_state::use_edited;
use super::icon::Icon;
use super::list_options::{
    use_available_columns, ColumnPicker, OptionsOf, ACTIONS, CHILDREN, ITEMS, QUANTITIES,
    VISIBILITY,
};
use super::states::{Message, MessageKind};
use super::tabs::{Choice, Switch};
use crate::logic::display_settings::DisplaySettings;

type SettingsEdit = Box<dyn FnOnce(&mut DisplaySettings)>;

/// One of the lists of a page, for [`DisplayDialog`].
#[derive(Clone, PartialEq)]
pub struct DisplayPart {
    /// What the list contains, e.g. `Items`. Also its heading if the user has chosen none.
    pub name: &'static str,
    pub list: OptionsOf,
    pub saved: DisplaySettings,
}

#[derive(Clone, Properties, PartialEq)]
pub struct DisplayDialogProps {
    pub open: bool,
    pub parts: Vec<DisplayPart>,
    pub saving: bool,
    pub error: Option<String>,
    pub on_close: Callback<()>,
    /// The changes of each part, in the same order.
    pub on_save: Callback<Vec<DisplayConfigurationPatch>>,
    pub test_id: &'static str,
}

/// How the lists of a page look.
#[function_component(DisplayDialog)]
pub fn display_dialog(props: &DisplayDialogProps) -> Html {
    html! {
        <Dialog
            id="display-dialog"
            open={props.open}
            title="Display"
            on_close={props.on_close.clone()}
            locked={props.saving}
        >
            <DisplayForm ..props.clone() />
        </Dialog>
    }
}

/// Exists only while the dialog is open, so it always starts with the stored settings.
#[function_component(DisplayForm)]
fn display_form(props: &DisplayDialogProps) -> Html {
    let shown = use_state_eq(|| 0usize);
    let drafts = {
        let parts = &props.parts;
        use_edited(|| parts.iter().map(|p| p.saved.clone()).collect::<Vec<_>>())
    };

    let onsubmit = {
        let (drafts, parts, on_save) = (drafts.clone(), props.parts.clone(), props.on_save.clone());
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let changes = drafts.iter().zip(&parts);
            on_save.emit(
                changes
                    .map(|(draft, part)| draft.patch(&part.saved))
                    .collect(),
            );
        })
    };
    let index = *shown;
    let edit = {
        let drafts = drafts.clone();
        Callback::from(move |edit: SettingsEdit| drafts.edit(move |all| edit(&mut all[index])))
    };

    html! {
        <form {onsubmit} data-testid={props.test_id}>
            if props.parts.len() > 1 {
                <Switch<usize>
                    label="Settings for"
                    choices={props.parts.iter().enumerate().map(|(value, part)| Choice {
                        value,
                        label: part.name,
                        icon: None,
                        test_id: None,
                    }).collect::<Vec<_>>()}
                    value={index}
                    onchange={move |part| shown.set(part)}
                />
            }
            <PartFields key={index} part={props.parts[index].clone()} draft={drafts[index].clone()} {edit} />
            if let Some(ref error) = props.error {
                <Message kind={MessageKind::Error}>{ error }</Message>
            }
            <div class="act">
                <Button disabled={props.saving} onclick={props.on_close.reform(|_: MouseEvent| ())}>
                    {"Cancel"}
                </Button>
                <Button kind={ButtonKind::Main} submit=true busy={props.saving}>
                    {"Save display"}
                </Button>
            </div>
        </form>
    }
}

impl OptionsOf {
    /// What the list can be sorted by besides the fields of items: stored value and label.
    fn sortings(&self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::RootCollections => &[
                ("", "Name"),
                (ReservedLabel::NUMBER_OF_ITEMS, "Number of items"),
                (
                    ReservedLabel::NUMBER_OF_CHILDREN,
                    "Number of subcollections",
                ),
                ("createdAt", "Date added"),
            ],
            Self::Items(_) | Self::TagItems => &[
                ("", "Name"),
                (ReservedLabel::QUANTITY, "Quantity"),
                ("createdAt", "Date added"),
            ],
            Self::RootWishlists => &[
                ("", "Name"),
                (ReservedLabel::NUMBER_OF_ITEMS, "Number of wishes"),
                (
                    ReservedLabel::NUMBER_OF_CHILDREN,
                    "Number of wishlists inside",
                ),
            ],
            Self::RootAlbums => &[
                ("", "Title"),
                (ReservedLabel::NUMBER_OF_ITEMS, "Number of photos"),
                (ReservedLabel::NUMBER_OF_CHILDREN, "Number of albums inside"),
            ],
            Self::Subcollections(_) | Self::SearchResults => &[],
        }
    }

    fn column_help(&self) -> &'static str {
        match self {
            Self::Items(_) | Self::SearchResults => "The grid shows the first two of them.",
            _ => "Only the list shows them.",
        }
    }
}

#[derive(Properties, PartialEq)]
struct PartFieldsProps {
    part: DisplayPart,
    draft: DisplaySettings,
    edit: Callback<SettingsEdit>,
}

#[function_component(PartFields)]
fn part_fields(props: &PartFieldsProps) -> Html {
    let DisplayPart { name, list, .. } = &props.part;
    let draft = &props.draft;
    let available = use_available_columns(list.clone(), &draft.options.columns);
    let set = |edit: fn(&mut DisplaySettings, String)| {
        props
            .edit
            .reform(move |value: String| Box::new(move |draft| edit(draft, value)))
    };

    let sortings = list.sortings();
    let fields: &[String] = match list {
        OptionsOf::Items(_) => &available.names,
        _ => &[],
    };
    let current = &draft.sorting_property;
    // The property was chosen in another app, or no item has the field anymore
    let unlisted = !sortings.iter().any(|(value, _)| value == current) && !fields.contains(current);
    let on_sort = {
        let types = available.types.clone();
        props.edit.reform(move |property: String| {
            let sorting_type = types.get(&property).cloned();
            Box::new(move |draft: &mut DisplaySettings| {
                draft.sorting_property = property;
                draft.sorting_type = sorting_type;
            })
        })
    };

    let switches = match list {
        OptionsOf::Items(_) | OptionsOf::SearchResults => &[VISIBILITY, ACTIONS, QUANTITIES][..],
        OptionsOf::RootWishlists | OptionsOf::RootAlbums => &[VISIBILITY, ACTIONS],
        OptionsOf::TagItems => &[],
        OptionsOf::RootCollections | OptionsOf::Subcollections(_) => {
            &[VISIBILITY, ACTIONS, CHILDREN, ITEMS]
        }
    };

    html! {
        <>
            <TextField
                id="display-heading"
                label="Heading"
                value={draft.heading.clone()}
                oninput={set(|draft, value| draft.heading = value)}
                help={format!("Shown above the {}. Leave empty for \u{201c}{name}\u{201d}.", name.to_lowercase())}
            />
            <div class="g2 k">
                <SelectField
                    id="display-mode"
                    label="Show as"
                    value={draft.display_mode.clone()}
                    onchange={set(|draft, value| draft.display_mode = value)}
                >
                    { view_options(&[("grid", "Grid"), ("list", "List")], &draft.display_mode) }
                </SelectField>
                if !sortings.is_empty() {
                    <SelectField
                        id="display-sort"
                        label="Sort by"
                        value={current.clone()}
                        onchange={on_sort}
                    >
                        { view_options(sortings, current) }
                        { for fields.iter().map(|field| html! {
                            <option value={field.clone()} selected={field == current}>{ field }</option>
                        }) }
                        if unlisted {
                            <option value={current.clone()} selected=true>{ current }</option>
                        }
                    </SelectField>
                    <SelectField
                        id="display-order"
                        label="Order"
                        value={draft.sorting_direction.clone()}
                        onchange={set(|draft, value| draft.sorting_direction = value)}
                    >
                        { view_options(
                            &[("ASC", "Ascending"), ("DESC", "Descending")],
                            &draft.sorting_direction,
                        ) }
                    </SelectField>
                }
            </div>
            if !switches.is_empty() {
            <fieldset class="group">
                <legend>{"In the list"}</legend>
                { for switches.iter().map(|&(label, field)| html! {
                    <Checkbox
                        {label}
                        checked={*field(&mut draft.options.clone())}
                        onchange={props.edit.reform(move |on| {
                            Box::new(move |draft: &mut DisplaySettings| *field(&mut draft.options) = on)
                        })}
                    />
                }) }
            </fieldset>
            }
            if list.has_columns() {
                <fieldset class="group">
                    <legend>{"Columns"}</legend>
                    <p class="help">{ list.column_help() }</p>
                    <ColumnPicker
                        chosen={draft.options.columns.clone()}
                        {available}
                        onchange={props.edit.reform(|columns| {
                            Box::new(move |draft: &mut DisplaySettings| draft.options.columns = columns)
                        })}
                    />
                </fieldset>
            }
        </>
    }
}

fn view_options(options: &[(&'static str, &'static str)], current: &str) -> Html {
    options
        .iter()
        .map(|&(value, label)| html! { <option {value} selected={value == current}>{ label }</option> })
        .collect()
}

#[derive(Properties, PartialEq)]
pub struct ModeSwitchProps {
    /// `grid` or `list`
    pub mode: String,
    pub onchange: Callback<&'static str>,
    pub label: AttrValue,
}

/// Changes between the pictures and the table of a list.
#[function_component(ModeSwitch)]
pub fn mode_switch(props: &ModeSwitchProps) -> Html {
    let choice = |value, label, icon| Choice {
        value,
        label,
        icon: Some(icon),
        test_id: None,
    };
    html! {
        <Switch<&'static str>
            label={props.label.clone()}
            choices={vec![choice("grid", "Grid", Icon::Grid), choice("list", "List", Icon::List)]}
            value={if props.mode == "list" { "list" } else { "grid" }}
            onchange={props.onchange.clone()}
        />
    }
}
