//! Shared setup for the live tests: a Laravel application on SQLite whose search engine is `elasticsearch`, and a
//! searchable `Article` model. Every test uses its own `SEARCH_PREFIX`, so tests share one server without colliding.

#![allow(dead_code, reason = "each test file uses what it needs")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::Application;
use laravel::config::Env;
use laravel::config::database::ConnectionConfig;
use laravel::config::search::{EngineConfig, Search as SearchConfig};
use laravel::db;
use laravel::model::model;
use laravel::search::Searchable;
use laravel_search_elasticsearch::{ElasticsearchConfig, Host, extend};

#[model(searchable)]
pub struct Article {
    pub id: i64,
    #[search(weight = 3)]
    pub title: String,
    #[search]
    pub body: String,
    #[search(filterable)]
    pub published: bool,
    #[search(filterable, sortable)]
    pub rank: i64,
    #[search(filterable)]
    pub note: Option<String>,
    #[search(text, filterable, sortable)]
    pub category: String,
}

impl Searchable for Article {}

/// The Elasticsearch under test, `ELASTICSEARCH_TEST_URL` (the compose file sets it).
pub fn es_url() -> String {
    std::env::var("ELASTICSEARCH_TEST_URL").unwrap_or_else(|_| "http://localhost:9200".to_owned())
}

pub fn config() -> ElasticsearchConfig {
    ElasticsearchConfig {
        hosts: vec![Host::parse(&es_url()).expect("a valid ELASTICSEARCH_TEST_URL")],
        ..ElasticsearchConfig::default()
    }
}

pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "lse-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temp directory");
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An application whose search engine is Elasticsearch with `config`, index names prefixed with `prefix`.
pub async fn app(dir: &Dir, prefix: &str, config: ElasticsearchConfig) -> Application {
    let url = format!("sqlite://{}?mode=rwc", dir.0.join("app.sqlite").display());
    let prefix = prefix.to_owned();
    let settings = config.clone();
    let application = Application::configure()
        .replace_env(Env::default())
        .with_config(move |app_config, _| {
            app_config.database.default = "primary".into();
            app_config.database.add_connection("primary", ConnectionConfig::new(url));
            app_config.set(SearchConfig {
                engine: EngineConfig::custom("elasticsearch").settings(settings).into(),
                prefix,
                ..SearchConfig::default()
            });
        })
        .with_services(|app| {
            extend(app.search(), None);
        })
        .create();
    application
        .scope(async || {
            db::default_connection()?
                .schema()
                .create("articles", |table| {
                    table.id();
                    table.string("title");
                    table.text("body");
                    table.boolean("published");
                    table.big_integer("rank");
                    table.string("note").nullable();
                    table.string("category");
                })
                .await
        })
        .await
        .expect("the articles table");

    application
}

/// Delete every index that starts with `prefix`, so a test starts clean and leaves nothing behind. It lists first and
/// deletes by name: Elasticsearch 8 refuses wildcard deletes by default.
pub async fn clean(prefix: &str) {
    let application = Application::configure().replace_env(Env::default()).create();
    let prefix = prefix.to_owned();
    application
        .scope(async move || {
            let listed = laravel::http::client::get(format!("{}/_cat/indices/{prefix}*?h=index&format=json", es_url()))
                .send()
                .await?;
            let rows: Vec<serde_json::Value> = listed.json().unwrap_or_default();
            for row in rows {
                if let Some(name) = row["index"].as_str() {
                    laravel::http::client::delete(format!("{}/{name}", es_url())).send().await?;
                }
            }
            Ok::<_, laravel::Error>(())
        })
        .await
        .expect("indexes cleaned");
}

pub fn titles(articles: &[Article]) -> Vec<&str> {
    articles.iter().map(|article| article.title.as_str()).collect()
}
