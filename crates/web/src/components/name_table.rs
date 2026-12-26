use yew::prelude::*;

use super::icon::Icon;
use super::menu::Menu;

#[derive(Properties, PartialEq)]
pub struct NameTableProps {
    /// Labels of the columns after the name, with a class: `r` for numbers, `hx` for columns that a
    /// phone does not show.
    pub columns: Vec<(&'static str, &'static str)>,
    /// Label of the first column.
    #[prop_or("Name")]
    pub name: &'static str,
    /// Whether the rows start with a cell `im`.
    #[prop_or_default]
    pub pictures: bool,
    /// Whether the last cell of each row is a [`view_row_menu`].
    #[prop_or(true)]
    pub actions: bool,
    /// The rows. Their cells need the same classes, and `data-label` where the value alone does not
    /// say what it is, because a phone shows no headings.
    pub children: Html,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// A table for entries that have nothing in common with items and collections.
#[function_component(NameTable)]
pub fn name_table(props: &NameTableProps) -> Html {
    html! {
        <div class="scroll">
            <table class={classes!("entries", (!props.pictures).then_some("names"))} data-testid={props.test_id.clone()}>
                <thead>
                    <tr>
                        if props.pictures {
                            <th class="im"><span class="sr">{"Picture"}</span></th>
                        }
                        <th class="nm">{ props.name }</th>
                        { for props.columns.iter().map(|&(label, class)| html! {
                            <th class={classes!((!class.is_empty()).then_some(class))}>{ label }</th>
                        }) }
                        if props.actions {
                            <th class="ac"><span class="sr">{"Actions"}</span></th>
                        }
                    </tr>
                </thead>
                <tbody>{ props.children.clone() }</tbody>
            </table>
        </div>
    }
}

/// The last cell of a row, with a menu for the entry `name`.
pub fn view_row_menu(name: &str, test_id: &'static str, entries: Html) -> Html {
    html! {
        <td class="ac">
            <Menu
                label={html! {
                    <>
                        { Icon::More }
                        <span class="sr">{ format!("Actions for {name}") }</span>
                    </>
                }}
                plain=true
                {test_id}
            >
                { entries }
            </Menu>
        </td>
    }
}

/// The entry of a menu that deletes something.
pub fn view_delete_entry(onclick: Callback<MouseEvent>, test_id: impl Into<AttrValue>) -> Html {
    html! {
        <button type="button" class="red" {onclick} data-testid={test_id.into()}>
            { Icon::Delete }{"Delete"}
        </button>
    }
}
