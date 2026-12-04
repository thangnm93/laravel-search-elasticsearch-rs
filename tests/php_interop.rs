//! Interop with the PHP driver: the index below was created and filled by the real
//! `babenkoivan/scout-elasticsearch-driver` 4.3.0, and the Rust crate reads and writes it.
//!
//! Needs the PHP side, so it is ignored by default; `tests/php/run.sh` seeds the index with PHP, runs this test, then
//! has PHP read what Rust wrote.

#![allow(missing_docs, reason = "the model is a test fixture")]

mod common;

use common::{Dir, es_url};
use laravel::model::{create, model};
use laravel::search::Searchable;
use laravel_search_elasticsearch::{ElasticsearchConfig, FieldOptions, IndexOptions};
use serde_json::Value;

/// The Rust view of PHP's `php_articles`: same index name through the prefix, `category` and `published` as exact
/// values, `title` weighted.
#[model(searchable, table = "php_articles")]
pub struct PhpArticle {
    pub id: i64,
    #[search(weight = 3)]
    pub title: String,
    #[search(filterable, sortable)]
    pub rank: i64,
    #[search(filterable)]
    pub category: String,
    #[search(filterable)]
    pub published: bool,
}

impl Searchable for PhpArticle {}

const INDEX: &str = "lse_interop_php_articles";

async fn es(path: &str) -> Value {
    laravel::http::client::get(format!("{}{path}", es_url()))
        .send()
        .await
        .expect("ES answers")
        .json::<Value>()
        .unwrap_or(Value::Null)
}

fn ids(raw: &Value) -> Vec<String> {
    let mut ids: Vec<String> = raw["hits"]["hits"]
        .as_array()
        .map(|hits| hits.iter().filter_map(|hit| hit["_id"].as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    ids.sort();
    ids
}

#[tokio::test]
#[ignore = "needs the PHP-seeded index: run tests/php/run.sh"]
async fn rust_reads_and_writes_the_index_that_the_php_driver_created() {
    // PHP's index is a migratable one: `lse_interop_php_articles` is an alias, with a `_write` alias beside it.
    let config = ElasticsearchConfig { document_refresh: Some("true".to_owned()), ..common::config() }
        // `category` is a plain `keyword` in PHP's mapping, so filters use the field itself, not `category.keyword`.
        .index(INDEX, IndexOptions::external().writable().write_alias().field("category", FieldOptions::keyword()));
    let dir = Dir::new("interop");
    let app = common::app(&dir, "lse_interop_", config).await;
    app.scope(async || {
        // The alias PHP created is there, and so is its write alias.
        assert!(es(&format!("/_alias/{INDEX}_write")).await.as_object().is_some_and(|aliases| aliases.len() == 1));

        // The Rust application's own table is empty, so read the hits raw: the ids are PHP's.
        let rust = PhpArticle::search("rust").raw().await?;
        assert_eq!(ids(&rust), ["1", "3"], "{rust}");
        // The PHP analyzer (`folding`: lowercase + asciifolding) is applied to the query too.
        let folded = PhpArticle::search("ao thun viet").raw().await?;
        assert_eq!(ids(&folded), ["2"], "{folded}");
        // Filters and sorts hit PHP's `keyword`, `integer` and `boolean` mappings.
        let programming = PhpArticle::search("").filter(PhpArticle::category.eq("programming")).raw().await?;
        assert_eq!(ids(&programming), ["1", "3"]);
        let published =
            PhpArticle::search("").filter(PhpArticle::published.eq(true)).filter(PhpArticle::rank.ge(25)).raw().await?;
        assert_eq!(ids(&published), ["1"]);
        let sorted = PhpArticle::search("").order_by(PhpArticle::rank.asc()).raw().await?;
        let in_order: Vec<&str> =
            sorted["hits"]["hits"].as_array().expect("hits").iter().filter_map(|hit| hit["_id"].as_str()).collect();
        assert_eq!(in_order, ["3", "2", "1"]);

        // Rust writes one more document through the write alias, with the id 100.
        laravel::db::default_connection()?
            .schema()
            .create("php_articles", |table| {
                table.id();
                table.string("title");
                table.big_integer("rank");
                table.string("category");
                table.boolean("published");
            })
            .await?;
        let row = laravel::search::without_syncing(async || {
            create!(PhpArticle {
                id: 100,
                title: "Written fromrust by the Rust crate",
                rank: 99,
                category: "rust",
                published: true
            })
            .await
        })
        .await?;
        laravel::search::sync(&row).await?;
        assert_eq!(es(&format!("/{INDEX}/_doc/100")).await["_source"]["rank"], 99);
        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}
