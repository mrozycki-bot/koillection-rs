//! Pure logic of the web app. Modules here must not use browser APIs (`web_sys`, `gloo`, Yew),
//! so that their unit tests run natively with `cargo test -p koillection-web`.

pub mod account_changes;
pub mod cancel;
pub mod changes;
pub mod charts;
pub mod check_queue;
pub mod columns;
pub mod countries;
pub mod datum_draft;
pub mod datum_value;
pub mod delete_texts;
pub mod display_settings;
pub mod format;
pub mod git_export_form;
pub mod git_server_lists;
pub mod github_pages_labels;
pub mod history_filter;
pub mod import_columns;
pub mod import_messages;
pub mod import_problems;
pub mod inventory;
pub mod item_changes;
pub mod markdown;
pub mod name_filter;
pub mod new_visibility;
pub mod paging;
pub mod rows;
pub mod search_builder;
pub mod table_sort;
pub mod template_changes;
pub mod upload_choice;
pub mod url_pattern;

#[cfg(test)]
mod contrast_tests;
