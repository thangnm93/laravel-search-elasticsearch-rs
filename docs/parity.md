# Parity with the PHP driver

Every test method of `babenkoivan/scout-elasticsearch-driver` v4.3.0 is ported, adapted to the Laravel for Rust
contract, or marked not applicable with a reason. Assertions are never weakened to make a test pass.

Deliberate deviations: bulk item errors are errors; searches ask Elasticsearch for ids only; hydration is the
framework's, so the three Eloquent `map*` tests (skipped upstream too) have no counterpart. Extras beyond parity, with
the rejected alternatives, are in [decisions.md](decisions.md).

## Parity matrix (upstream tests v4.3.0, 66 test methods)
Status: P = ported, A = adapted (reason), N = not applicable (reason).
Counts: total 66 | P 48 | A 15 | N 3 (re-checked at the end of the task).

### tests/ElasticEngineTest.php (9)
| PHP | Rust (`tests/parity_engine.rs`) | |
|---|---|---|
| testBuildSearchQueryPayloadCollection | engine_build_search_query_payload_collection | P |
| testBuildFilterQueryPayloadCollection | engine_build_filter_query_payload_collection | P |
| testCount | engine_count (payload equality + live `_count`) | A: Rust `count` returns u64 from real ES |
| testSearchRaw | engine_search_raw (payload equality + live) | A: also runs live |
| testMapIds | engine_map_ids | A: returns JSON ids, no Laravel Collection |
| testMapWithoutTrashed | - | N: upstream `markTestSkipped`; Eloquent hydration, framework loads models |
| testMapWithTrashed | - | N: same |
| testMapReturnDatabaseCollection | - | N: same |
| testGetTotalCount | engine_get_total_count | P |

### tests/HighlightTest.php (1)
| testGetter | highlight_getter (`tests/parity_engine.rs`) | P |

### tests/Builders/SearchBuilderTest.php (1)
| testRule | search_builder_rule (`tests/parity_builders.rs`) | A: rules are `Rule` values, compared by count/kind |

### tests/Builders/FilterBuilderTest.php (31) -> `tests/parity_builders.rs`
| PHP | Rust | |
|---|---|---|
| testCreationWithSoftDelete | filter_builder_creation_with_soft_delete | P |
| testCreationWithoutSoftDelete | filter_builder_creation_without_soft_delete | P |
| testWhereEq | filter_builder_where_eq | P |
| testWhereNotEq | filter_builder_where_not_eq | P |
| testWhereGt | filter_builder_where_gt | P |
| testWhereGte | filter_builder_where_gte | P |
| testWhereLt | filter_builder_where_lt | P |
| testWhereLte | filter_builder_where_lte (as upstream, `>=`) + filter_builder_where_lte_real | P |
| testWhereIn | filter_builder_where_in | P |
| testWhereNotIn | filter_builder_where_not_in | P |
| testWhereBetween | filter_builder_where_between | P |
| testWhereNotBetween | filter_builder_where_not_between | P |
| testWhereExists | filter_builder_where_exists | P |
| testWhereNotExists | filter_builder_where_not_exists | P |
| testWhereMatch | filter_builder_where_match | P |
| testWhereNotMatch | filter_builder_where_not_match | P |
| testWhereRegexp | filter_builder_where_regexp | P |
| testWhen | filter_builder_when | P |
| testWhereGeoDistance | filter_builder_where_geo_distance | P |
| testWhereGeoBoundingBox | filter_builder_where_geo_bounding_box | P |
| testWhereGeoPolygon | filter_builder_where_geo_polygon | P |
| testWhereGeoShape | filter_builder_where_geo_shape | P |
| testOrderBy | filter_builder_order_by | P |
| testOrderRaw | filter_builder_order_raw | P |
| testWith | filter_builder_with | A: stored only; Rust loads models in `indexed()` |
| testFrom | filter_builder_from | P |
| testCollapse | filter_builder_collapse | P |
| testSelect | filter_builder_select | P |
| testWithTrashed | filter_builder_with_trashed | P |
| testOnlyTrashed | filter_builder_only_trashed | P |
| testMinScore | filter_builder_min_score | P |

### tests/Indexers (10) -> `tests/parity_indexers.rs`
Models become `IndexedDocument{key,data,trashed}`; mocks of `ElasticClient` become payload equality on the payload the
indexer builds (the exact array handed to the PHP client), and each is also sent to real ES in `live_parity.rs`.
| SingleIndexerTest: testUpdateWithDisabledSoftDelete / testUpdateWithEnabledSoftDelete / testUpdateWithSpecifiedDocumentRefreshOption / testDelete / testDeleteWithSpecifiedDocumentRefreshOption | single_indexer_update_with_disabled_soft_delete / ..._enabled_soft_delete / ..._document_refresh / single_indexer_delete / single_indexer_delete_with_document_refresh | A x5: payload equality + live round trip instead of a mocked facade |
| BulkIndexerTest: same five | bulk_indexer_* | A x5: same |

### tests/Payloads (14) -> `tests/parity_payloads.rs`
| RawPayloadTest: testSet, testSetIfNotEmpty, testSetIfNotNull, testHas, testAdd, testAddIfNotEmpty, testGet | raw_payload_set, _set_if_not_empty, _set_if_not_null, _has, _add, _add_if_not_empty, _get | P x7 |
| IndexPayloadTest: testDefault, testUseAlias, testSet | index_payload_default, _use_alias, _set | P x3 |
| TypePayloadTest: testDefault, testSet | type_payload_default, _set | P x2 |
| DocumentPayloadTest: testDefault, testSet | document_payload_default, _set | P x2 |
