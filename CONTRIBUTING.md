# Contributing

- Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `chore:`).
- Before a PR run, in Docker (see [docs/testing.md](docs/testing.md)): `cargo fmt --all --check`,
  `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --all-features`,
  `cargo test --doc --features laravel/database-sqlite`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features laravel/database-sqlite`.
- The crate alone has no database driver, which Laravel for Rust requires once `search` is on, so anything that builds
  only the library (doc, doctests, packaging) needs `--features laravel/database-sqlite`. Release:
  `cargo publish --dry-run --features laravel/database-sqlite`, then the same without `--dry-run`.
- Tests run against a real Elasticsearch; do not weaken assertions to make a test pass.
- Keep the public API small and mirror Laravel for Rust's naming.
