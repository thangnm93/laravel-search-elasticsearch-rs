//! The engine against a real Elasticsearch (`ELASTICSEARCH_TEST_URL`; see `docker-compose.test.yml`), through a Laravel
//! application and its searchable `Article` model, as an application uses it.

mod common;

use common::{Article, Dir, clean, config, es_url, titles};
use laravel::db::col;
use laravel::model::create;
use laravel::testing::MakesConsoleRequests;
use laravel_search_elasticsearch::{Error, FieldOptions, FilterBuilder, IndexOptions, QueryMode, Rule, SearchRule};
use serde_json::{Value, json};

fn visible() -> laravel_search_elasticsearch::ElasticsearchConfig {
    laravel_search_elasticsearch::ElasticsearchConfig { document_refresh: Some("true".to_owned()), ..config() }
}

async fn es(path: &str) -> Value {
    laravel::http::client::get(format!("{}{path}", es_url()))
        .send()
        .await
        .expect("ES answers")
        .json::<Value>()
        .unwrap_or(Value::Null)
}

async fn seed() -> laravel::Result<()> {
    for (title, body, published, rank, note, category) in [
        ("Rust for web developers", "Ownership and borrowing", true, 30, Some("a"), "programming"),
        ("Go concurrency", "Channels compared with rust futures", true, 10, None, "programming"),
        ("Shipping on Fridays", "Deploys and releases", true, 20, Some("b"), "ops"),
        ("Rust drafts", "Unpublished notes", false, 5, None, "programming"),
    ] {
        create!(Article { title, body, published, rank, note: note.map(str::to_owned), category }).await?;
    }
    Ok(())
}

#[tokio::test]
async fn sync_index_creates_the_index_with_the_mapping_derived_from_the_marks() {
    let prefix = "lse_sync_";
    clean(prefix).await;
    let dir = Dir::new("sync");
    let app = common::app(&dir, prefix, visible()).await;
    app.scope(async || {
        app.command("search:index Article")
            .await
            .assert_successful()
            .assert_error_output_contains("Index `lse_sync_articles` synced.");
        // Running it again leaves the index as it is.
        app.command("search:index Article").await.assert_successful();
        let mapping = es("/lse_sync_articles/_mapping").await;
        let properties = &mapping["lse_sync_articles"]["mappings"]["properties"];
        assert_eq!(properties["id"]["type"], "long");
        assert_eq!(properties["title"]["type"], "text");
        assert!(properties["title"].get("fields").is_none(), "an unsorted text field has no keyword sub-field");
        assert_eq!(properties["category"]["fields"]["keyword"]["type"], "keyword");
        assert_eq!(properties["published"]["type"], "boolean");
        assert_eq!(properties["rank"]["type"], "long");
        assert_eq!(mapping["lse_sync_articles"]["mappings"]["dynamic"], "false");
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn upsert_creates_a_missing_index_and_text_search_uses_the_weights() {
    let prefix = "lse_text_";
    clean(prefix).await;
    let dir = Dir::new("text");
    let app = common::app(&dir, prefix, visible()).await;
    app.scope(async || {
        seed().await?;
        // "rust" is in two titles (weight 3) and one body (weight 1): title matches rank first.
        let found = Article::search("rust").get().await?;
        assert_eq!(titles(&found)[2..], ["Go concurrency"]);
        assert_eq!(found.len(), 3);
        // Case-insensitive, analysed text.
        assert_eq!(Article::search("OWNERSHIP").get().await?.len(), 1);
        // Blank terms match everything.
        assert_eq!(Article::search("").get().await?.len(), 4);
        // A search with no match.
        assert!(Article::search("kubernetes").get().await?.is_empty());
        let raw = Article::search("rust").raw().await?;
        assert!(raw["hits"]["hits"].as_array().is_some_and(|hits| hits.len() == 3));
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn every_filter_kind_sort_and_pagination() {
    let prefix = "lse_filter_";
    clean(prefix).await;
    let dir = Dir::new("filter");
    let app = common::app(&dir, prefix, visible()).await;
    app.scope(async || {
        seed().await?;
        let ranks = async |search: laravel::search::Query<Article>| -> laravel::Result<Vec<i64>> {
            let found = search.order_by(Article::rank.asc()).get().await?;
            Ok(found.iter().map(|article| article.rank).collect())
        };
        let all = || Article::search("");
        assert_eq!(ranks(all().filter(Article::published.eq(true))).await?, [10, 20, 30]);
        assert_eq!(ranks(all().filter(Article::published.ne(true))).await?, [5]);
        assert_eq!(ranks(all().filter(Article::rank.lt(20))).await?, [5, 10]);
        assert_eq!(ranks(all().filter(Article::rank.le(20))).await?, [5, 10, 20]);
        assert_eq!(ranks(all().filter(Article::rank.gt(20))).await?, [30]);
        assert_eq!(ranks(all().filter(Article::rank.ge(20))).await?, [20, 30]);
        assert_eq!(ranks(all().filter(Article::rank.is_in([5, 30]))).await?, [5, 30]);
        assert_eq!(ranks(all().filter(Article::rank.is_not_in([5, 30]))).await?, [10, 20]);
        // Text field: exact match on the keyword sub-field.
        assert_eq!(ranks(all().filter(Article::category.eq("ops"))).await?, [20]);
        assert_eq!(ranks(all().filter(Article::category.is_in(["ops", "programming"]))).await?.len(), 4);
        // IS NULL / IS NOT NULL.
        assert_eq!(ranks(all().filter(col("note").is_null())).await?, [5, 10]);
        assert_eq!(ranks(all().filter(col("note").is_not_null())).await?, [20, 30]);
        // Filters combine; the key is filterable without a mark.
        assert_eq!(
            ranks(Article::search("rust").filter(Article::published.eq(true)).filter(Article::rank.gt(10))).await?,
            [30]
        );
        let first = Article::query().order_by(Article::id.asc()).first().await?.expect("a row");
        assert_eq!(all().filter(Article::id.eq(first.id)).get().await?.len(), 1);
        // Sort: descending rank, and by a text field through its keyword.
        let sorted = all().order_by(Article::rank.desc()).get().await?;
        assert_eq!(
            titles(&sorted),
            ["Rust for web developers", "Shipping on Fridays", "Go concurrency", "Rust drafts"]
        );
        let by_category = all().order_by(Article::category.asc()).order_by(Article::rank.asc()).get().await?;
        assert_eq!(
            titles(&by_category),
            ["Shipping on Fridays", "Rust drafts", "Go concurrency", "Rust for web developers"]
        );
        // Pagination: window and exact total.
        let page = all().order_by(Article::rank.asc()).paginate(3).await?;
        assert_eq!(page.total(), 4);
        let limited = all().order_by(Article::rank.asc()).limit(2).get().await?;
        assert_eq!(titles(&limited), ["Rust drafts", "Go concurrency"]);
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn deleting_a_row_removes_its_document_and_flush_removes_all() {
    let prefix = "lse_delete_";
    clean(prefix).await;
    let dir = Dir::new("delete");
    let app = common::app(&dir, prefix, visible()).await;
    app.scope(async || {
        seed().await?;
        let article = Article::query().filter(Article::rank.eq(30)).first().await?.expect("the rust article");
        article.delete().await?;
        assert_eq!(Article::search("rust").get().await?.len(), 2);
        app.command("search:flush Article").await.assert_successful().assert_error_output_contains("flushed");
        assert!(Article::search("").get().await?.is_empty());
        assert_eq!(es("/lse_delete_articles/_count").await["count"], 0);
        // Flushing and searching an index that does not exist is fine.
        app.command("search:delete-index Article").await.assert_successful();
        app.command("search:flush Article").await.assert_successful();
        assert!(Article::search("rust").get().await?.is_empty());
        app.command("search:delete-index Article")
            .await
            .assert_successful()
            .assert_error_output_contains("nothing to delete");
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn import_command_writes_every_row_in_chunks() {
    let prefix = "lse_import_";
    clean(prefix).await;
    let dir = Dir::new("import");
    let config = laravel_search_elasticsearch::ElasticsearchConfig {
        bulk_documents: 2,
        document_refresh: Some("wait_for".to_owned()),
        ..config()
    };
    let app = common::app(&dir, prefix, config).await;
    app.scope(async || {
        laravel::search::without_syncing(seed).await?;
        assert!(Article::search("").get().await?.is_empty());
        app.command("search:index Article").await.assert_successful();
        app.command("search:import Article")
            .await
            .assert_successful()
            .assert_error_output_contains("4 `Article` rows imported");
        assert_eq!(Article::search("").get().await?.len(), 4);
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn refresh_option_controls_when_writes_become_searchable() {
    let prefix = "lse_refresh_";
    // `wait_for` needs a refresh to come: with the interval disabled it would not.
    for (suffix, refresh, interval, expected) in
        [("none_", None, "-1", 0), ("true_", Some("true"), "-1", 1), ("wait_", Some("wait_for"), "1s", 1)]
    {
        let prefix = format!("{prefix}{suffix}");
        let config = laravel_search_elasticsearch::ElasticsearchConfig {
            document_refresh: refresh.map(str::to_owned),
            indexes: [(
                format!("{prefix}articles"),
                IndexOptions::new().settings(json!({ "refresh_interval": interval })),
            )]
            .into(),
            ..config()
        };
        clean(&prefix).await;
        let dir = Dir::new("refresh");
        let app = common::app(&dir, &prefix, config).await;
        app.scope(async || {
            create!(Article { title: "Rust", body: "", published: true, rank: 1, note: None, category: "c" }).await?;
            assert_eq!(Article::search("rust").get().await?.len(), expected, "refresh = {refresh:?}");
            Ok::<_, laravel::Error>(())
        })
        .await
        .unwrap();
        clean(&prefix).await;
    }
}

#[tokio::test]
async fn externally_managed_indexes_are_protected() {
    let prefix = "lse_external_";
    clean(prefix).await;
    // Another application builds the index.
    let dir = Dir::new("external-owner");
    let owner = common::app(&dir, prefix, visible()).await;
    owner.scope(async || seed().await).await.unwrap();
    let guarded = visible().index(format!("{prefix}articles"), IndexOptions::external());
    let dir = Dir::new("external");
    let app = common::app(&dir, prefix, guarded).await;
    app.scope(async || {
        // It reads the other application's documents (raw: this application's own table is empty)...
        let raw = Article::search("rust").raw().await?;
        assert_eq!(raw["hits"]["hits"].as_array().map(Vec::len), Some(3));
        // ...`search:index` leaves it alone, and the destructive commands refuse.
        app.command("search:index Article").await.assert_successful();
        app.command("search:flush Article").await.assert_failed().assert_error_output_contains("externally managed");
        app.command("search:delete-index Article")
            .await
            .assert_failed()
            .assert_error_output_contains("externally managed");
        // A write is refused too, and the document stays out.
        let article = laravel::search::without_syncing(async || {
            create!(Article { title: "Intruder", body: "", published: true, rank: 1, note: None, category: "c" }).await
        })
        .await?;
        let error = laravel::search::sync(&article).await.unwrap_err();
        assert!(
            matches!(error.downcast_ref::<Error>(), Some(Error::ExternallyManaged { operation: "upsert", .. })),
            "{error}"
        );
        assert_eq!(es("/lse_external_articles/_count").await["count"], 4);
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    // `writable()` lets Rust write documents but still protects the schema.
    let writable = visible().index(format!("{prefix}articles"), IndexOptions::external().writable());
    let dir = Dir::new("external-writable");
    let app = common::app(&dir, prefix, writable).await;
    app.scope(async || {
        create!(Article { title: "Allowed", body: "", published: true, rank: 1, note: None, category: "c" }).await?;
        // The new row has id 1 in this application's table, so it replaced document 1.
        assert_eq!(es("/lse_external_articles/_doc/1").await["_source"]["title"], "Allowed");
        app.command("search:flush Article").await.assert_failed();
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn a_dead_first_host_fails_over_to_the_next_and_all_dead_is_a_typed_error() {
    let prefix = "lse_failover_";
    clean(prefix).await;
    let mut failing = visible();
    failing.hosts.insert(0, laravel_search_elasticsearch::Host::parse("http://127.0.0.1:1").unwrap());
    let dir = Dir::new("failover");
    let app = common::app(&dir, prefix, failing).await;
    app.scope(async || {
        seed().await?;
        for _ in 0..4 {
            assert_eq!(Article::search("rust").get().await?.len(), 3);
        }
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    let dead = laravel_search_elasticsearch::ElasticsearchConfig {
        hosts: vec![
            laravel_search_elasticsearch::Host::parse("http://127.0.0.1:1").unwrap(),
            laravel_search_elasticsearch::Host::parse("http://127.0.0.1:2").unwrap(),
        ],
        ..config()
    };
    let dir = Dir::new("dead");
    let app = common::app(&dir, prefix, dead).await;
    app.scope(async || {
        let error = Article::search("rust").get().await.map(|_| ()).unwrap_err();
        let Some(Error::NoAliveNodes { operation, causes }) = error.downcast_ref::<Error>() else {
            panic!("expected NoAliveNodes, got {error}");
        };
        assert_eq!(operation, "search");
        assert_eq!(causes.len(), 2);
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn soft_deleted_rows_are_hidden_with_the_soft_delete_option() {
    let prefix = "lse_soft_";
    clean(prefix).await;
    let config = laravel_search_elasticsearch::ElasticsearchConfig { soft_delete: true, ..visible() }
        .index(format!("{prefix}articles"), IndexOptions::new().trashed_field("note"));
    let dir = Dir::new("soft");
    let app = common::app(&dir, prefix, config).await;
    app.scope(async || {
        seed().await?;
        // Rows with a non-null `note` count as trashed here.
        assert_eq!(Article::search("").get().await?.len(), 2);
        let trashed = Article::search("").options(FilterBuilder::new(true).only_trashed().options()).get().await?;
        assert_eq!(trashed.len(), 2);
        let all = Article::search("").options(json!({ "elasticsearch": { "with_trashed": true } })).get().await?;
        assert_eq!(all.len(), 4);
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn the_write_alias_receives_the_writes_and_search_reads_the_index() {
    let prefix = "lse_alias_";
    clean(prefix).await;
    let config = visible().index(format!("{prefix}articles"), IndexOptions::new().write_alias());
    let dir = Dir::new("alias");
    let app = common::app(&dir, prefix, config).await;
    app.scope(async || {
        app.command("search:index Article").await.assert_successful();
        assert!(es("/_alias/lse_alias_articles_write").await.get("lse_alias_articles").is_some());
        seed().await?;
        assert_eq!(Article::search("rust").get().await?.len(), 3);
        // Re-running keeps the alias and adds nothing.
        app.command("search:index Article").await.assert_successful();
        let aliases = es("/_alias/lse_alias_articles_write").await;
        assert_eq!(aliases.as_object().map(serde_json::Map::len), Some(1));
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn vietnamese_text_is_found_without_diacritics_with_a_custom_analyzer() {
    let prefix = "lse_vi_";
    clean(prefix).await;
    // A custom analyzer: standard tokenizer, lowercase, asciifolding (folds Vietnamese diacritics).
    let options = IndexOptions::new()
        .settings(json!({ "analysis": { "analyzer": { "folding": {
            "type": "custom", "tokenizer": "standard", "filter": ["lowercase", "asciifolding"]
        } } } }))
        .field("title", FieldOptions::default().mapping(json!({ "type": "text", "analyzer": "folding" })));
    let config = visible().index(format!("{prefix}articles"), options);
    let dir = Dir::new("vi");
    let app = common::app(&dir, prefix, config).await;
    app.scope(async || {
        app.command("search:index Article").await.assert_successful();
        create!(Article {
            title: "Áo thun nam Việt Nam",
            body: "",
            published: true,
            rank: 1,
            note: None,
            category: "c"
        })
        .await?;
        create!(Article { title: "Quần jean", body: "", published: true, rank: 2, note: None, category: "c" }).await?;
        assert_eq!(titles(&Article::search("ao thun").get().await?), ["Áo thun nam Việt Nam"]);
        assert_eq!(titles(&Article::search("viet").get().await?), ["Áo thun nam Việt Nam"]);
        assert_eq!(titles(&Article::search("ÁO").get().await?), ["Áo thun nam Việt Nam"]);
        // `sync_index` again: the analysis settings are already there, so nothing changes.
        app.command("search:index Article").await.assert_successful();
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn a_failed_bulk_item_is_a_typed_error_not_silence() {
    let prefix = "lse_bulk_";
    clean(prefix).await;
    // `title` mapped as an integer: every document fails to parse, while the bulk request itself returns 200.
    let options = IndexOptions::new().field("title", FieldOptions::default().mapping(json!({ "type": "integer" })));
    let dir = Dir::new("bulk");
    let app = common::app(&dir, prefix, visible().index(format!("{prefix}articles"), options)).await;
    app.scope(async || {
        app.command("search:index Article").await.assert_successful();
        // A model event reports a failed sync and keeps the write; `search::sync` returns the error.
        let article = laravel::search::without_syncing(async || {
            create!(Article { title: "not a number", body: "", published: true, rank: 1, note: None, category: "c" })
                .await
        })
        .await?;
        let error = laravel::search::sync(&article).await.unwrap_err();
        let Some(Error::Bulk { failed, first, .. }) = error.downcast_ref::<Error>() else { panic!("{error}") };
        assert_eq!(*failed, 1);
        // Elasticsearch 7 names this `mapper_parsing_exception`, 8 renamed it `document_parsing_exception`.
        let kind = first["index"]["error"]["type"].as_str().unwrap_or_default();
        assert!(matches!(kind, "mapper_parsing_exception" | "document_parsing_exception"), "{first}");
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn semantic_search_is_a_clear_typed_error() {
    let prefix = "lse_semantic_";
    clean(prefix).await;
    let dir = Dir::new("semantic");
    let app = common::app(&dir, prefix, visible()).await;
    app.scope(async || {
        let error = Article::search("pasta").semantic().get().await.map(|_| ()).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("semantic") || text.contains("embedding"), "{text}");
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

/// A rule that highlights the weighted fields: the PHP `SearchRule::buildHighlightPayload`.
struct Highlighting;

impl SearchRule for Highlighting {
    fn build_highlight_payload(&self, _: &laravel_search_elasticsearch::SearchBuilder) -> Option<Value> {
        Some(json!({ "fields": { "title": { "type": "plain" } } }))
    }
}

#[tokio::test]
async fn builder_options_named_rules_highlight_and_deep_pagination() {
    let prefix = "lse_options_";
    clean(prefix).await;
    let config = visible().named_rule("highlight", Rule::new(Highlighting));
    let dir = Dir::new("options");
    let app = common::app(&dir, prefix, config).await;
    app.scope(async || {
        seed().await?;
        // A named rule adds a highlight, which the raw response carries (`Highlight::of_hit`).
        let raw = Article::search("rust").options(json!({ "elasticsearch": { "rules": ["highlight"] } })).raw().await?;
        // The body-only match has no highlight; the title matches do.
        let hit = raw["hits"]["hits"]
            .as_array()
            .and_then(|hits| hits.iter().find(|hit| hit.get("highlight").is_some()))
            .expect("a highlighted hit");
        let highlight = laravel_search_elasticsearch::Highlight::of_hit(hit).expect("a highlight");
        assert!(
            highlight
                .get("titleAsString")
                .is_some_and(|value| value.as_str().is_some_and(|text| text.contains("<em>")))
        );
        // The PHP builder's clauses, min_score and collapse reach the request.
        let builder =
            FilterBuilder::new(false).where_exists("note").where_op("rank", ">=", 20).collapse("category.keyword");
        let found = Article::search("").options(builder.options()).get().await?;
        assert_eq!(found.len(), 2);
        let collapsed =
            Article::search("").options(FilterBuilder::new(false).collapse("category.keyword").options()).get().await?;
        assert_eq!(collapsed.len(), 2);
        let none = Article::search("rust").options(FilterBuilder::new(false).min_score(1000.0).options()).get().await?;
        assert!(none.is_empty());
        // A raw `query` option replaces the generated one, as the other engines' options do.
        let raw_query =
            Article::search("ignored").options(json!({ "query": { "match": { "title": "fridays" } } })).get().await?;
        assert_eq!(titles(&raw_query), ["Shipping on Fridays"]);
        // Deep pagination past `max_result_window` is `search_after`: pass it as an option.
        let first = Article::search("").order_by(Article::rank.asc()).limit(2).raw().await?;
        let after = first["hits"]["hits"][1]["sort"].clone();
        let next = Article::search("")
            .order_by(Article::rank.asc())
            .limit(2)
            .options(json!({ "search_after": after }))
            .get()
            .await?;
        assert_eq!(titles(&next), ["Shipping on Fridays", "Rust for web developers"]);
        // A search that asks too deep gets Elasticsearch's own error, typed.
        let error = Article::search("").limit(20_000).get().await.map(|_| ()).unwrap_err();
        assert!(matches!(error.downcast_ref::<Error>(), Some(Error::Status { status: 400, .. })), "{error}");
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean(prefix).await;
}

#[tokio::test]
async fn query_modes_choose_how_terms_are_parsed() {
    let prefix = "lse_mode_";
    clean(prefix).await;
    let dir = Dir::new("mode");
    // `query_string`: operators work and a syntax error is Elasticsearch's 400. `simple_query_string` never fails.
    let app = common::app(&dir, prefix, visible()).await;
    app.scope(async || {
        seed().await?;
        assert_eq!(Article::search("rust AND NOT go").get().await?.len(), 2);
        let broken = Article::search("rust (").get().await.map(|_| ()).unwrap_err();
        assert!(matches!(broken.downcast_ref::<Error>(), Some(Error::Status { status: 400, .. })));
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    let prefix = "lse_mode2_";
    clean(prefix).await;
    let config =
        visible().index(format!("{prefix}articles"), IndexOptions::new().query_mode(QueryMode::SimpleQueryString));
    let dir = Dir::new("mode2");
    let app = common::app(&dir, prefix, config).await;
    app.scope(async || {
        seed().await?;
        assert_eq!(Article::search("rust (").get().await?.len(), 3);
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
    clean("lse_mode_").await;
    clean(prefix).await;
}
