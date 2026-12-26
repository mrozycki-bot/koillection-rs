use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use futures_util::future::join_all;
use koillection_shared::{extract_id_from_iri, ItemDto, LoanDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::button::Button;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::entry_grid::view_item_cover;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::name_table::{view_delete_entry, view_row_menu, NameTable};
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::{title_with_count, use_paged_list};
use crate::components::states::{Empty, Message, MessageKind};
use crate::components::toast::use_toaster;
use crate::formats::{use_formats, Formats};
use crate::logic::format::format_count;
use crate::logic::paging::{filtered_page, Entry, Page};
use crate::router::Route;

/// A loan with its item, which is unknown until it is loaded.
#[derive(Clone, PartialEq)]
struct LoanRow {
    loan: LoanDto,
    item: Option<ItemDto>,
    /// The names of the item and of the person, for the filter. They contain no line breaks, so
    /// that a match never spans both.
    names: String,
}

impl LoanRow {
    fn new(loan: LoanDto, item: Option<ItemDto>) -> Self {
        let name = item.as_ref().map_or("", |item| &item.name);
        Self {
            names: format!("{name}\n{}", loan.lent_to),
            loan,
            item,
        }
    }
}

impl Entry for LoanRow {
    fn id(&self) -> &str {
        &self.loan.id
    }
}

/// Items by their id. A loan only names the id, so every item needs a request of its own.
#[derive(Clone, Default)]
struct Items(Rc<RefCell<HashMap<String, ItemDto>>>);

impl Items {
    async fn fetch(&self, id: &str) -> Option<ItemDto> {
        let known = self.0.borrow().get(id).cloned();
        if known.is_some() {
            return known;
        }
        let item = api::fetch_item(id).await.ok()?;
        self.0.borrow_mut().insert(id.to_string(), item.clone());
        Some(item)
    }

    /// Adds the items to the loans.
    async fn join(&self, loans: Vec<LoanDto>) -> Vec<LoanRow> {
        let rows = loans.into_iter().map(|loan| async move {
            let item = match item_id(&loan) {
                Some(id) => self.fetch(id).await,
                None => None,
            };
            LoanRow::new(loan, item)
        });
        join_all(rows).await
    }
}

impl PartialEq for Items {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

fn item_id(loan: &LoanDto) -> Option<&str> {
    loan.item.as_deref().map(extract_id_from_iri)
}

/// The item names are needed only to filter by them. Otherwise the loans do not wait for them.
async fn fetch_rows(
    items: Items,
    returned: bool,
    filter: String,
    page: usize,
) -> Result<Page<LoanRow>, String> {
    let needs_names = !filter.is_empty();
    filtered_page(
        filter,
        page,
        |row: &LoanRow| &row.names,
        |page| {
            let items = items.clone();
            async move {
                let loans = api::fetch_loans(returned, page).await?;
                let entries = if needs_names {
                    items.join(loans.entries).await
                } else {
                    let row = |loan| LoanRow::new(loan, None);
                    loans.entries.into_iter().map(row).collect()
                };
                Ok(Page {
                    entries,
                    total: loans.total,
                })
            }
        },
    )
    .await
}

#[function_component(LoansPage)]
pub fn loans_page() -> Html {
    let formats = use_formats();
    let toaster = use_toaster();
    let filter = use_name_filter();
    let active = use_paged_list::<LoanRow>();
    let returned = use_paged_list::<LoanRow>();
    let items = use_memo((), |()| Items::default());
    // Without the filter
    let lent_out = use_state_eq(|| None::<usize>);
    let error = use_state(|| None::<String>);
    let confirm = use_state(|| None::<ConfirmRequest>);

    // Not in an effect with a counter, so that two quick changes cannot count as one. The shown
    // loans stay until the answer.
    let reload = {
        let active = active.clone();
        let returned = returned.clone();
        let items = items.clone();
        Callback::from(move |filter: String| {
            for (list, is_returned) in [(active.clone(), false), (returned.clone(), true)] {
                let items = (*items).clone();
                let filter = filter.clone();
                spawn_local(async move {
                    list.replace(move |page| {
                        fetch_rows(items.clone(), is_returned, filter.clone(), page)
                    })
                    .await;
                });
            }
        })
    };
    {
        let reload = reload.clone();
        use_effect_with(filter.applied().to_string(), move |filter| {
            reload.emit(filter.clone());
        });
    }
    let on_changed = {
        let applied = filter.applied().to_string();
        reload.reform(move |()| applied.clone())
    };
    {
        let total = active
            .list()
            .total()
            .filter(|_| filter.applied().is_empty());
        let lent_out = lent_out.clone();
        use_effect_with(total, move |total| {
            if total.is_some() {
                lent_out.set(*total);
            }
        });
    }

    let on_return = {
        let on_changed = on_changed.clone();
        let error = error.clone();
        Callback::from(move |loan_id: String| {
            let on_changed = on_changed.clone();
            let error = error.clone();
            let toaster = toaster.clone();
            spawn_local(async move {
                match api::return_loan(&loan_id).await {
                    Ok(_) => {
                        error.set(None);
                        toaster.show("The item is back.");
                        on_changed.emit(());
                    }
                    Err(err) => error.set(Some(format!(
                        "The item could not be marked as returned: {err}"
                    ))),
                }
            });
        })
    };
    let on_delete = {
        let confirm = confirm.clone();
        Callback::from(move |loan: LoanDto| {
            let on_changed = on_changed.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "loan to",
                &loan.lent_to,
                "The loan disappears from the history of the item. The item is kept.",
                move || {
                    let id = loan.id.clone();
                    let on_changed = on_changed.clone();
                    async move {
                        api::delete_loan(&id).await?;
                        on_changed.emit(());
                        Ok(())
                    }
                },
            )));
        })
    };

    let view_rows = |rows: &[LoanRow], is_returned: bool| {
        let columns = if is_returned {
            vec![("Lent to", ""), ("Since", ""), ("Returned", "")]
        } else {
            vec![("Lent to", ""), ("Since", ""), ("", "bt")]
        };
        html! {
            <NameTable name="Item" pictures=true {columns}>
                { for rows.iter().map(|row| html! {
                    <LoanTableRow
                        key={row.loan.id.clone()}
                        row={row.clone()}
                        items={(*items).clone()}
                        formats={formats.clone()}
                        on_return={on_return.clone()}
                        on_delete={on_delete.clone()}
                    />
                }) }
            </NameTable>
        }
    };
    let is_filtered = !filter.applied().is_empty();
    let nothing_returned = returned.list().is_known_empty();
    let facts = lent_out.map(|count| format!("{} lent out", format_count(count)).into());

    html! {
        <AppLayout title="Loans">
            <div data-testid="loans-page">
                <PageHead title="Loans" facts={facts.into_iter().collect::<Vec<_>>()}>
                    { filter.view("Filter by item or person") }
                </PageHead>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                <section data-testid="active-loans-section">
                    <SectionHead title="Lent out" />
                    { active.view(
                        "active loans",
                        if is_filtered {
                            view_no_match()
                        } else {
                            html! {
                                <Empty
                                    title="Nothing is lent out"
                                    text="Open an item and choose Lend to remember who has it."
                                    test_id="loans-empty"
                                />
                            }
                        },
                        |rows| view_rows(rows, false),
                    ) }
                </section>

                if is_filtered || !nothing_returned {
                    <section data-testid="returned-loans-section">
                        <SectionHead
                            title={title_with_count("Returned", returned.list().total())}
                        />
                        { returned.view(
                            "returned loans",
                            view_no_match(),
                            |rows| view_rows(rows, true),
                        ) }
                    </section>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct LoanTableRowProps {
    row: LoanRow,
    items: Items,
    formats: Formats,
    on_return: Callback<String>,
    on_delete: Callback<LoanDto>,
}

/// A row that loads the name and the picture of its item.
#[function_component(LoanTableRow)]
fn loan_table_row(props: &LoanTableRowProps) -> Html {
    let LoanTableRowProps {
        row: LoanRow { loan, item, .. },
        formats,
        ..
    } = props;
    let loaded = use_state(|| None::<ItemDto>);
    {
        let loaded = loaded.clone();
        let items = props.items.clone();
        let id = item_id(loan).filter(|_| item.is_none()).map(str::to_string);
        use_effect_with(id, move |id| {
            let id = id.clone();
            spawn_page_task(async move {
                if let Some(id) = id {
                    loaded.set(items.fetch(&id).await);
                }
            })
        });
    }
    let item = item.as_ref().or(loaded.as_ref());
    let name = item.map_or("Item", |item| &item.name);
    let on_return = {
        let id = loan.id.clone();
        props.on_return.reform(move |_: MouseEvent| id.clone())
    };
    let on_delete = {
        let loan = loan.clone();
        props.on_delete.reform(move |_: MouseEvent| loan.clone())
    };
    let is_returned = loan.returned_at.is_some();
    let test_id = if is_returned {
        "loan-row-returned"
    } else {
        "loan-row-active"
    };

    html! {
        <tr data-testid={test_id}>
            <td class="im">
                { match item {
                    Some(item) => view_item_cover(item),
                    None => html! { <span class="cv" /> },
                } }
            </td>
            <td class="nm">
                if let Some(id) = item_id(loan) {
                    <NavLink to={Route::ItemDetail { id: id.to_string() }}>{ name }</NavLink>
                } else {
                    { "—" }
                }
            </td>
            <td data-label="Lent to">{ &loan.lent_to }</td>
            <td data-label="Since">{ formats.day(&loan.lent_at) }</td>
            if let Some(ref returned_at) = loan.returned_at {
                // The button stores the current time, but the API also takes a day
                <td data-label="Returned">{ formats.day_or_timestamp(returned_at) }</td>
            } else {
                <td class="bt">
                    <Button
                        small=true
                        onclick={on_return.clone()}
                        test_id="mark-loan-returned-btn"
                    >
                        {"Returned"}
                    </Button>
                </td>
            }
            { view_row_menu(&format!("the loan to {}", loan.lent_to), "loan-menu", html! {
                <>
                    if !is_returned {
                        <button type="button" onclick={on_return}>
                            { Icon::Check }{"Mark as returned"}
                        </button>
                        <hr />
                    }
                    { view_delete_entry(on_delete, "delete-loan-btn") }
                </>
            }) }
        </tr>
    }
}
