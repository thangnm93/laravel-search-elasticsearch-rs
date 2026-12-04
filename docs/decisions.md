# Decisions: extras beyond PHP parity

Parity (the 66 upstream tests) is in [parity.md](parity.md). Everything here is on top of it, reported separately. Each extra
passes one of two tests: (a) a capability the built-in Laravel for Rust engines have and an app expects from a search
driver, or (b) a failure that would otherwise be silent or take production down. No knob exists without a test.

## Kept

| Extra | Kind | Why | Rejected alternative | Test |
|---|---|---|---|---|
| Bulk item errors become `Error::Bulk` | b | A bulk request answers `200` while items fail; PHP ignores the `errors` flag, so an index drifts unnoticed. | Log and continue (the PHP behaviour). | `a_failed_bulk_item_is_a_typed_error_not_silence` |
| Retry with backoff on `429`/`503` (`retries`, 3) | b | Back-pressure from a busy node is transient; failing the write loses data, retrying at once makes it worse. | Retry on every 5xx (a `500` is rarely transient and a write may have run). | `client_resilience.rs` (counts) |
| Round-robin, failover on connection errors, dead-host window | b | The PHP Elasticsearch client takes several hosts and fails over between them; the framework client has one base URL. A timed-out write is not resent: the node may have run it. | One host only. | `a_dead_first_host_fails_over...`, `client_resilience.rs` |
| Bulk chunking by count and by bytes (`bulk_documents`, `bulk_bytes`) | b | One `search:import` chunk can pass the `http.max_content_length` (100 MB) with large documents. | Count only. | `import_command_writes_every_row_in_chunks` |
| Externally managed indexes (`IndexOptions::external()`, `.writable()`) | b | Rust must read the PHP application's indexes without being able to flush, delete or re-map them by a stray `search:flush`. | A global read-only flag (too coarse: some indexes are Rust's). | `externally_managed_indexes_are_protected`, `php_interop.rs` |
| Field overrides (`FieldOptions::keyword()`, `.exact()`, `.mapping()`) | a | PHP mappings differ from what the marks derive (`category` is a plain `keyword`). Without it filters hit `category.keyword` and match nothing. Found by the interop test. | Derive from the live mapping (a query per search). | `php_interop.rs` |
| `track_total_hits` only when `count` is asked | a | The default stops counting at 10,000; `paginate()` needs the exact total, and a search that does not need it should not pay for it. | Always exact (slow on large indexes). | `every_filter_kind_sort_and_pagination` |
| `_source: false` and a sort tie-break on the key | a | Only ids are read back (the framework loads models); the tie-break makes pages stable. | Return `_source` (bytes for nothing). | `parity_engine.rs`, `live_engine.rs` |
| `search.options` merges into the body; `{"elasticsearch": {...}}` carries PHP builder features (`must`, `must_not`, `orders`, `collapse`, `min_score`, named `rules`, `with_trashed`, `only_trashed`) | a | The framework's own channel for engine specifics; the same one the built-in engines use. | A second builder type bypassing `Model::search` (a parallel API). | `builder_options_named_rules_highlight_and_deep_pagination`, `soft_deleted_rows...` |
| `search_after` deep pagination as an option, not an API | a | `from + size` stops at `max_result_window` (10,000); the option already reaches the body. A typed error from Elasticsearch shows when you go too deep. | A `Cursor` type in the crate. | same test |
| Index `write_alias()` and `refresh` (`document_refresh`) | a | Port of PHP `Migratable` and `scout_elastic.document_refresh`; refresh decides when a write is searchable. | Always refresh (slow bulk). | `the_write_alias...`, `refresh_option_controls...` |
| Custom analyzer settings and Vietnamese folding through `IndexOptions::settings` | a | Indexes often need a custom analyzer (here lowercase + asciifolding); proves the settings and mapping path with real Vietnamese text. | A built-in analyzer preset (a knob nobody asked for). | `vietnamese_text_is_found_without_diacritics...` |
| Semantic or hybrid search is `Error::Config`, not an empty result | a | A silent empty page looks like "no results". | Fall back to text. | `semantic_search_is_a_clear_typed_error` |
| ES 8.x run | a | Applications are moving off 7.x. Wire format is the same typeless API; only `mapper_parsing_exception` was renamed. | 7.x only. | whole suite on 8.17.4 |

## Rejected

- **OpenSearch 2.x**: not run; the 7.10 fork diverged (`_type`, `track_total_hits` defaults) and nobody has asked for it yet.
- **Alias-swap reindex machinery** (`elastic:migrate`): PHP only creates the alias, the data copy is the application's job.
- **Version-conflict handling**: no external versioning is used (documents are overwritten by `_id`, like PHP).
- **Scroll / PIT API**: no PHP counterpart and no caller; `search_after` covers deep reads.
- **Per-request timeout option**: one `timeout` setting; `reqwest` timeouts apply per call.

## Observations (not changed)

- Running two Elasticsearch containers at once on an 8 GB Docker VM gets one OOM-killed (exit 137): stop `es` before
  starting `es8`.
