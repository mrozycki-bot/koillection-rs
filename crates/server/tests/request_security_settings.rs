//! Starts the real binary to check that wrong security settings stop it.

use std::process::{Command, Output};

fn serve(settings: &[(&str, &str)]) -> Output {
    let dir = tempfile::tempdir().expect("temporary directory");
    Command::new(env!("CARGO_BIN_EXE_koillection-server"))
        .arg("serve")
        .current_dir(dir.path())
        .env_remove("CORS_ALLOW_ORIGIN")
        .env_remove("COOKIE_SECURE")
        .env_remove("TRUSTED_PROXIES")
        .env_remove("OIDC_ISSUER")
        .env_remove("OIDC_CLIENT_ID")
        .env_remove("OIDC_CLIENT_SECRET")
        .env_remove("OIDC_PUBLIC_URL")
        .env_remove("OIDC_BUTTON_LABEL")
        .env("APP_SECRET", "a-value-only-i-know")
        // Not a usable URL, so a start that gets past the settings fails at once on the database
        .env("DATABASE_URL", "no-database")
        .env("UPLOADS_DIR", dir.path().join("uploads"))
        .envs(settings.iter().copied())
        .output()
        .expect("run koillection-server")
}

fn gets_past_the_settings(output: &Output) -> bool {
    String::from_utf8_lossy(&output.stdout).contains("Starting koillection-server")
}

#[test]
fn wrong_settings_stop_the_start_with_an_explanation() {
    for (name, value) in [
        ("CORS_ALLOW_ORIGIN", "*"),
        ("COOKIE_SECURE", "yes"),
        ("TRUSTED_PROXIES", "nginx"),
        ("OIDC_ISSUER", "https://id.example.com"),
    ] {
        let output = serve(&[(name, value)]);
        assert!(!output.status.success());
        assert!(!gets_past_the_settings(&output), "started with {name}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(name), "{stderr}");
    }
}

#[test]
fn valid_missing_and_empty_settings_are_accepted() {
    for settings in [
        [].as_slice(),
        &[
            ("CORS_ALLOW_ORIGIN", ""),
            ("COOKIE_SECURE", ""),
            ("TRUSTED_PROXIES", ""),
            ("OIDC_ISSUER", ""),
        ],
        &[
            ("CORS_ALLOW_ORIGIN", "^https?://.*$"),
            ("COOKIE_SECURE", "always"),
            ("TRUSTED_PROXIES", "127.0.0.1, fd00::/8"),
        ],
        &[
            ("OIDC_ISSUER", "https://id.example.com/"),
            ("OIDC_CLIENT_ID", "koillection"),
            ("OIDC_CLIENT_SECRET", "secret"),
            ("OIDC_PUBLIC_URL", "https://koi.example.com"),
        ],
    ] {
        assert!(gets_past_the_settings(&serve(settings)), "{settings:?}");
    }
}
