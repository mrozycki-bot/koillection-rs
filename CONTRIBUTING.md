# Contributing & Quality Gates

Every stage and commit in `koillection-rs` must satisfy all of the following quality gates before being considered complete:

## 1. Formatting
- `cargo fmt --all -- --check` must pass with **zero diffs**.

## 2. Linting (Zero Warnings)
- `cargo clippy --workspace --all-targets -- -D warnings` must pass with **zero warnings**.
- `cargo clippy --target wasm32-unknown-unknown -p koillection-web -- -D warnings` must pass with **zero warnings**.
- `#[expect(...)]` attributes are allowed **only** in rare cases where a lint cannot reasonably be satisfied; **every `#[expect(...)]` must include an inline comment immediately above it explaining why it is necessary**.
- Never use `#[allow(...)]` to silence clippy warnings.

## 3. Unit & Integration Tests
- `cargo test --workspace` must pass 100%.
- All new domain logic (search normalization, visibility cascade, cached-values calculation, advanced search SQL builder, scraper extraction/SSRF guard, import validation/ZIP security) must have thorough unit tests.

## 4. E2E Regression Gate
- All E2E tests specified for the current stage **and all E2E tests from every previous stage** must pass.
- **Never** add `#[ignore]`, `.skip()`, `.fixme()`, loosen assertions, or delete/modify existing E2E test expectations to make a stage pass. If a test fails, fix the implementation. If a genuine bug in a Stage 1 test is discovered, verify the fix against the Legacy PHP instance first and confirm both implementations pass.

## 5. Database & Drop-In Parity
- Never alter existing `koi_*` table names, column names, UUID `CHAR(36)` PK types (UUID v7 for new rows), `koi_log.object_class` PHP FQCN values (`App\Entity\*`), relative upload paths (`uploads/...`, no leading slash), or JSON column schemas in ways that break compatibility with an existing Koillection v1.9.1 PostgreSQL database.
