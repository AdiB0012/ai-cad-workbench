---
paths:
  - "**/*.rs"
  - "**/Cargo.toml"
---

# Rust

- One Cargo workspace at the repository root. Crates are named `acw-*` and live in `crates/`. `Cargo.lock` is committed.
- Before you finish: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- Library crates return typed errors, one error enum per crate. No `unwrap()` or `expect()` outside tests, except for invariants documented at the call.
- Async code runs on Tokio. Never block the runtime: geometry, slicer calls and heavy file work run in workers, `spawn_blocking` or their own process. The UI must answer within 100 ms (NF-05).
- Lengths are `f64` millimetres. Use unit-suffixed names (`wall_mm`) or newtypes; never pass a bare number whose unit is unclear.
- Serialised project files use stable key order (for example `BTreeMap`) and pretty-printing, so git diffs stay readable.
- No clock and no random numbers in rebuild, tool or check paths.
- Every outgoing connection (HTTP, and MQTT and FTP for the printer) goes through `acw-net`. Don't add `reqwest` or any other network client to another crate (AD-08).
- Keep the crate boundaries from `docs/architecture.md`. A new crate needs a reason.
