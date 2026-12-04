# laravel-search-elasticsearch-rs

[![crates.io](https://img.shields.io/crates/v/laravel-search-elasticsearch-rs.svg)](https://crates.io/crates/laravel-search-elasticsearch-rs)
[![docs.rs](https://docs.rs/laravel-search-elasticsearch-rs/badge.svg)](https://docs.rs/laravel-search-elasticsearch-rs)
[![ci](https://github.com/thangnm93/laravel-search-elasticsearch-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/thangnm93/laravel-search-elasticsearch-rs/actions/workflows/ci.yml)
[![license](https://img.shields.io/crates/l/laravel-search-elasticsearch-rs.svg)](LICENSE.md)

An Elasticsearch search engine for [Laravel for Rust](https://crates.io/crates/laravel-rust). It follows the built-in
engines for configuration and behaviour, and mirrors the PHP `babenkoivan/scout-elasticsearch-driver` 4.3.0 so a Rust service and a PHP application can share the same indexes.

## Install

```toml
[dependencies]
laravel = { package = "laravel-rust", version = "0.2", features = ["database-mysql"] }
laravel-search-elasticsearch-rs = "0.1"
```

The engine turns on Laravel for Rust's `search` feature, which needs a database driver: keep `database-mysql`, or use
`database-postgres` or `database-sqlite`. Without one the build stops at the framework's `compile_error!`.

## Use

```rust,ignore
use laravel_search_elasticsearch::ElasticsearchServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(ElasticsearchServiceProvider);
});
```

Then `SEARCH_ENGINE=elasticsearch` and `ELASTICSEARCH_HOST=http://localhost:9200`. Models use `#[model(searchable)]`
as with any engine; `search:index`, `search:import`, `search:flush` and `search:delete-index` work as usual.

## What it does

- PHP payloads, indexers (single/bulk), rules, `FilterBuilder`/`SearchBuilder` and write aliases, ported 1:1 and tested
  against the 66 upstream tests ([docs/parity.md](docs/parity.md)).
- Production safety: bulk item errors are `Error::Bulk`, retry on 429/503, failover across hosts, bulk chunking by
  count and size, protected externally managed indexes.
- Reads and writes indexes that PHP created ([docs/usage.md](docs/usage.md)).
- Elasticsearch 7.17 and 8.x.

Docs: [usage](docs/usage.md), [configuration](docs/configuration.md), [index mapping](docs/index-mapping.md),
[parity](docs/parity.md), [testing](docs/testing.md).

## License

MIT, see [LICENSE.md](LICENSE.md).
