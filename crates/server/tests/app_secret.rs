//! Starts the real binary to check which commands need `APP_SECRET`.

use std::process::{Command, Output};

/// Not a usable URL, so a command that gets past the secret check fails at once on the database.
const NO_DATABASE: &str = "no-database";

fn run(command: &str, app_secret: Option<&str>) -> Output {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_koillection-server"));
    cmd.arg(command)
        .current_dir(dir.path())
        .env_remove("APP_SECRET")
        .env_remove("APP_SECRET_PREVIOUS")
        .env("DATABASE_URL", NO_DATABASE)
        .env("UPLOADS_DIR", dir.path().join("uploads"));
    if let Some(secret) = app_secret {
        cmd.env("APP_SECRET", secret);
    }
    cmd.output().expect("run koillection-server")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn serve_refuses_to_start_without_its_own_app_secret() {
    for secret in [None, Some(""), Some("dev-app-secret")] {
        let output = run("serve", secret);
        assert!(!output.status.success(), "started with {secret:?}");
        let stderr = stderr(&output);
        assert!(stderr.contains("APP_SECRET is"), "{secret:?}: {stderr}");
    }
}

#[test]
fn serve_accepts_a_valid_app_secret_without_printing_it() {
    let output = run("serve", Some("a-value-only-i-know"));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = stderr(&output);
    assert!(stdout.contains("Starting koillection-server"), "{stdout}");
    assert!(!stderr.contains("APP_SECRET"), "{stderr}");
    assert!(!stdout.contains("a-value-only-i-know"));
    assert!(!stderr.contains("a-value-only-i-know"));
}

#[test]
fn maintenance_commands_do_not_need_an_app_secret() {
    let output = run("refresh-cached-values", None);
    let stderr = stderr(&output);
    // It got as far as the database
    assert!(!output.status.success());
    assert!(!stderr.contains("APP_SECRET"), "{stderr}");
}
