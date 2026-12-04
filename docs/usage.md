# Usage

## Engine

Register `ElasticsearchServiceProvider`; it adds the `elasticsearch` driver and reads `ElasticsearchConfig` from the
environment. To configure in code:

```rust,ignore
let settings = ElasticsearchConfig { hosts: vec![Host::parse("http://es:9200")?], ..Default::default() };
EngineConfig::custom("elasticsearch").settings(settings)
```

Index names are `SEARCH_PREFIX` plus the model's index name. Per-index options are keyed by that full name:
`config.index("prod_products", IndexOptions::new().write_alias())`.

## Searching

`Model::search(terms)` builds `query_string` over the weighted `#[search(weight = n)]` fields (all fields when none are
marked). Blank terms match everything. Filters (`eq`, `ne`, `lt`..`ge`, `is_in`, `is_not_in`, null checks) and sorts use
the exact field: `<name>.keyword` for `text`, the field itself otherwise.

PHP builder features go through the search options:
`Model::search(t).options(FilterBuilder::new(soft_delete).where_exists("x").collapse("k.keyword").options())`.
`{"elasticsearch": {"rules": ["name"]}}` picks named rules; a top-level `query`, `search_after`, `highlight` in options
reach the request body. Semantic and hybrid searches return `Error::Config`.

Hits carry ids only (`_source: false`); the framework loads the models. `raw()` returns the full response, with
`highlight` per hit (`Highlight::of_hit`).

## Writes

`upsert` uses the configured indexer (`bulk` by default). `document_refresh` (`true`/`wait_for`) decides when a write is
searchable. Model events keep the write when a sync fails and report the error; `laravel::search::sync(&model)`
returns it. Failures are typed: downcast `laravel::Error` to `laravel_search_elasticsearch::Error`
(`NoAliveNodes`, `Status`, `Bulk`, `ExternallyManaged`, `Config`).

## Indexes that PHP maintains

```rust,ignore
config.index("lse_products", IndexOptions::external().writable().write_alias()
    .field("category", FieldOptions::keyword()));
```

`external()` makes `search:index` skip the index and `search:flush`, `search:delete-index` and writes fail with
`ExternallyManaged`; `.writable()` allows document writes only. `write_alias()` writes to `<name>_write` as PHP's
`Migratable` does. `FieldOptions::keyword()`, `.exact(..)`, `.named(..)`, `.mapping(..)` describe fields whose PHP
mapping differs from the derived one. Typed PHP indexes are read through the typeless API; `use_types` sends
`/<index>/<type>/..` paths for a 6.x-style client.
