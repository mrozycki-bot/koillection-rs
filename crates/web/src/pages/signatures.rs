use koillection_shared::SignatureDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::router::Route;

#[function_component(SignaturesPage)]
pub fn signatures_page() -> Html {
    let signatures = use_state(Vec::<SignatureDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let signatures = signatures.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((), move |_| {
            loading.set(true);
            spawn_local(async move {
                match api::fetch_signatures().await {
                    Ok(list) => {
                        signatures.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <AppLayout title="Signatures">
            <div data-testid="signatures-page">
                <div class="page-header">
                    <h1>{"Signatures"}</h1>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Grid} label="Loading signatures..." />
                } else if signatures.is_empty() {
                    if error.is_none() {
                        <Empty
                            title="No signatures yet."
                            text="Add a Signature datum to an item to see it here."
                            test_id="signatures-empty"
                        />
                    }
                } else {
                    <div class="entity-grid" data-testid="signatures-grid">
                        { for signatures.iter().map(|sig| {
                            let thumb = sig.image_small_thumbnail.as_deref().or(sig.image.as_deref());
                            let item_id = sig.item_id.clone();
                            html! {
                                <Link<Route>
                                    to={Route::ItemDetail { id: item_id }}
                                    classes="entity-card"
                                >
                                    <div class="entity-card-cover" style="background-color: var(--soft); color: var(--mute);">
                                        if let Some(img) = thumb {
                                            <img loading="lazy" src={format!("/{img}")} alt={sig.item_name.clone()} />
                                        } else {
                                            <span>{"✍"}</span>
                                        }
                                    </div>
                                    <div class="entity-card-body" data-testid={format!("signature-card-{}", sig.id)}>
                                        <div class="entity-card-title">{ &sig.item_name }</div>
                                        if let Some(ref lbl) = sig.label {
                                            <div class="entity-card-meta">{ lbl }</div>
                                        }
                                    </div>
                                </Link<Route>>
                            }
                        }) }
                    </div>
                }
            </div>
        </AppLayout>
    }
}
