use gloo_timers::future::TimeoutFuture;
use koillection_shared::{GitHostKeyDto, GitHubPagesConfigDto, VisibilityWarningItemDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::confirm_dialog::ConfirmRequest;
use crate::components::form_state::{use_edited, use_page_open, Edited, PageOpen};
use crate::components::page_task::spawn_page_task;
use crate::components::toast::{use_toaster, Toaster};
use crate::logic::git_export_form::{ExportForm, Secret};
use crate::logic::github_pages_labels::is_running;

const POLL_MS: u32 = 1_500;

/// The key of an SSH server that the user has to confirm.
#[derive(Clone, PartialEq)]
pub struct UnconfirmedHostKey {
    pub message: String,
    pub key: GitHostKeyDto,
    pub previous_fingerprint: Option<String>,
}

/// What the user has to decide before an export goes on.
#[derive(Clone, Default, PartialEq)]
pub struct Questions {
    /// Entries that an export would publish although they are not public.
    pub entries: Option<Vec<VisibilityWarningItemDto>>,
    /// Confirms exactly these entries.
    token: Option<String>,
    pub host_key: Option<UnconfirmedHostKey>,
}

/// The state of the page and everything that its buttons do.
#[derive(Clone)]
pub struct Export {
    /// The settings and the last result, as the server has them.
    pub config: Edited<GitHubPagesConfigDto>,
    pub form: Edited<ExportForm>,
    pub questions: Edited<Questions>,
    pub error: UseStateHandle<Option<String>>,
    /// How the last test of the connection ended.
    pub connection: UseStateHandle<Option<Result<String, String>>>,
    pub saving: UseStateHandle<bool>,
    pub has_saved: UseStateHandle<bool>,
    pub testing: UseStateHandle<bool>,
    pub starting: UseStateHandle<bool>,
    pub generating: UseStateHandle<bool>,
    toaster: Toaster,
    page_open: PageOpen,
}

#[hook]
pub fn use_export(loaded: &GitHubPagesConfigDto) -> Export {
    let export = Export {
        config: use_edited(|| loaded.clone()),
        form: use_edited(|| loaded.into()),
        questions: use_edited(Questions::default),
        error: use_state(|| None),
        connection: use_state(|| None),
        saving: use_state(|| false),
        has_saved: use_state(|| false),
        testing: use_state(|| false),
        starting: use_state(|| false),
        generating: use_state(|| false),
        toaster: use_toaster(),
        page_open: use_page_open(),
    };
    {
        let config = export.config.clone();
        use_effect_with(is_running(&export.config), move |&running| {
            spawn_page_task(async move {
                if !running {
                    return;
                }
                // The effect ends this loop once the export has ended
                loop {
                    TimeoutFuture::new(POLL_MS).await;
                    if let Ok(new) = api::fetch_github_pages_config().await {
                        config.edit(|config| *config = new);
                    }
                }
            })
        });
    }
    export
}

impl Export {
    pub fn is_exporting(&self) -> bool {
        *self.starting || is_running(&self.config)
    }

    pub fn save(&self) {
        let form = (*self.form).clone();
        self.error.set(None);
        let request = match form.request() {
            Ok(request) => request,
            Err(err) => return self.error.set(Some(err)),
        };
        self.questions
            .edit(|questions| *questions = Questions::default());
        self.connection.set(None);
        self.has_saved.set(false);
        self.saving.set(true);
        let this = self.clone();
        spawn_local(async move {
            match api::update_github_pages_config(&request).await {
                Ok(saved) => {
                    let from_server = ExportForm::from(&saved);
                    this.form.edit(move |current| {
                        if *current == form {
                            *current = from_server;
                        } else {
                            // What was saved must not be sent again
                            if current.token == form.token {
                                current.token = Secret::Keep;
                            }
                            if current.ssh_key == form.ssh_key {
                                current.ssh_key = Secret::Keep;
                            }
                        }
                    });
                    this.config.edit(|config| *config = saved);
                    this.has_saved.set(true);
                }
                Err(err) => this.error.set(Some(err)),
            }
            this.saving.set(false);
        });
    }

    pub fn refresh(&self) {
        let config = self.config.clone();
        spawn_local(async move {
            if let Ok(new) = api::fetch_github_pages_config().await {
                config.edit(|config| *config = new);
            }
        });
    }

    async fn make_ssh_key(self) -> Result<(), String> {
        self.generating.set(true);
        self.error.set(None);
        let result = api::generate_github_pages_ssh_key().await;
        if let Ok(ref key) = result {
            let public_key = key.ssh_public_key.clone();
            self.form.edit(|form| {
                form.auth_method = "ssh".to_string();
                form.ssh_key = Secret::Keep;
            });
            self.config.edit(|config| {
                config.ssh_public_key = Some(public_key);
                config.has_ssh_private_key = true;
            });
            self.refresh();
            self.toaster
                .show("New key made. Add its public part to the repository.");
        }
        self.generating.set(false);
        result.map(|_| ())
    }

    /// Asks first if there is a key already.
    pub fn new_ssh_key(&self, confirm: &UseStateHandle<Option<ConfirmRequest>>) {
        let this = self.clone();
        if self.config.ssh_public_key.is_some() || self.config.has_ssh_private_key {
            confirm.set(Some(ConfirmRequest::new(
                "Replace the SSH key?",
                "The current key is deleted. Exports fail until you add the new public key to the repository.",
                "Replace key",
                move || this.clone().make_ssh_key(),
            )));
            return;
        }
        spawn_local(async move {
            let error = this.error.clone();
            if let Err(err) = this.make_ssh_key().await {
                error.set(Some(err));
            }
        });
    }

    pub fn test_connection(&self) {
        self.testing.set(true);
        self.connection.set(None);
        self.questions.edit(|questions| questions.host_key = None);
        let this = self.clone();
        spawn_local(async move {
            let result = match api::test_github_pages_connection().await {
                Ok(answer) if answer.ok => Some(Ok(answer.message)),
                Ok(answer) => match answer.host_key {
                    Some(key) => {
                        let host_key = Some(UnconfirmedHostKey {
                            message: answer.message,
                            key,
                            previous_fingerprint: answer.previous_fingerprint,
                        });
                        this.questions
                            .edit(|questions| questions.host_key = host_key);
                        None
                    }
                    None => Some(Err(answer.message)),
                },
                Err(err) => Some(Err(err)),
            };
            this.connection.set(result);
            this.testing.set(false);
        });
    }

    /// Trusts exactly the key that is shown, and then tests the login.
    pub fn trust_host_key(&self) {
        let Some(shown) = self.questions.host_key.clone() else {
            return;
        };
        self.testing.set(true);
        let this = self.clone();
        spawn_local(async move {
            match api::confirm_github_pages_host_key(shown.key.key).await {
                Ok(new) => {
                    this.config.edit(|config| *config = new);
                    this.test_connection();
                }
                Err(err) => {
                    this.questions.edit(|questions| questions.host_key = None);
                    this.connection.set(Some(Err(err)));
                    this.testing.set(false);
                }
            }
        });
    }

    /// `confirmed` publishes the entries of the question. If they changed since, the server asks
    /// again.
    pub fn start(&self, confirmed: bool) {
        self.starting.set(true);
        self.error.set(None);
        let token = self.questions.token.clone().filter(|_| confirmed);
        let previous_export_at = self.config.last_export_at.clone();
        let this = self.clone();
        spawn_local(async move {
            match api::trigger_github_pages_export(confirmed, token).await {
                Ok(answer) if answer.requires_confirmation => {
                    this.questions.edit(|questions| {
                        questions.entries = Some(answer.warnings);
                        questions.token = answer.confirmation_token;
                    });
                }
                Ok(answer) if answer.ok => {
                    this.questions.edit(|questions| questions.entries = None);
                    // The export starts with a short delay. Until then the server still has the
                    // result of the one before.
                    for _ in 0..8 {
                        TimeoutFuture::new(POLL_MS).await;
                        if !this.page_open.get() {
                            return;
                        }
                        if let Ok(new) = api::fetch_github_pages_config().await {
                            let started =
                                is_running(&new) || new.last_export_at != previous_export_at;
                            this.config.edit(|config| *config = new);
                            if started {
                                break;
                            }
                        }
                    }
                }
                Ok(answer) => this.error.set(Some(answer.message)),
                Err(err) => this.error.set(Some(err)),
            }
            this.starting.set(false);
        });
    }
}
