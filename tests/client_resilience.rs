//! The client's retry and failover, against the framework's HTTP fake (the wire behaviour against a real server is in
//! `live_engine.rs`). These pin the counts: how many requests each failure produces.

use laravel::Application;
use laravel::config::Env;
use laravel::http::client;
use laravel_search_elasticsearch::client::{Method, Request};
use laravel_search_elasticsearch::{ElasticClient, ElasticsearchConfig, Error, Host};
use serde_json::json;

fn config(hosts: &[&str], retries: u32) -> ElasticsearchConfig {
    ElasticsearchConfig {
        hosts: hosts.iter().map(|host| Host::parse(host).expect("a host")).collect(),
        retries,
        ..ElasticsearchConfig::default()
    }
}

fn get() -> Request {
    Request::new("search", Method::Get, "/idx/_search")
}

fn app() -> Application {
    Application::configure().replace_env(Env::default()).create()
}

#[tokio::test]
async fn a_503_is_retried_until_the_node_answers() {
    app()
        .scope(async || {
            let http = client::fake().with(
                "*es1.test*",
                client::sequence().push(503).push(429).push(client::response().json(json!({ "hits": { "hits": [] } }))),
            );
            let reply = ElasticClient::new(&config(&["http://es1.test:9200"], 3)).send(get()).await.expect("answered");
            assert_eq!(reply.status, 200);
            http.assert_sent_count(3);
        })
        .await;
}

#[tokio::test]
async fn retries_are_bounded_and_the_last_status_is_a_typed_error() {
    app()
        .scope(async || {
            let http = client::fake().with(
                "*es1.test*",
                client::response().status(503).json(json!({ "error": { "type": "unavailable", "reason": "busy" } })),
            );
            let error = ElasticClient::new(&config(&["http://es1.test:9200"], 2)).send(get()).await.unwrap_err();
            assert!(matches!(error, Error::Status { status: 503, .. }), "{error}");
            http.assert_sent_count(2);
        })
        .await;
}

#[tokio::test]
async fn a_client_error_is_not_retried() {
    app()
        .scope(async || {
            let http = client::fake().with(
                "*es1.test*",
                client::response()
                    .status(400)
                    .json(json!({ "error": { "type": "parsing_exception", "reason": "bad" } })),
            );
            let error = ElasticClient::new(&config(&["http://es1.test:9200"], 5)).send(get()).await.unwrap_err();
            assert!(matches!(error, Error::Status { status: 400, .. }));
            http.assert_sent_count(1);
        })
        .await;
}

#[tokio::test]
async fn an_ignored_status_is_a_reply_not_an_error() {
    app()
        .scope(async || {
            let http = client::fake().with("*es1.test*", 404);
            let reply = ElasticClient::new(&config(&["http://es1.test:9200"], 3))
                .send(get().ignoring(&[404]))
                .await
                .expect("ignored");
            assert_eq!(reply.status, 404);
            http.assert_sent_count(1);
        })
        .await;
}

#[tokio::test]
async fn a_dead_node_fails_over_and_is_skipped_while_it_is_marked_dead() {
    app()
        .scope(async || {
            let http = client::fake()
                .with("*dead.test*", client::failed_connection())
                .with("*live.test*", json!({ "ok": true }));
            let elastic = ElasticClient::new(&config(&["http://dead.test:9200", "http://live.test:9200"], 3));
            // Round-robin starts at the dead node: one failed attempt, then the live one answers.
            assert_eq!(elastic.send(get()).await.expect("failover").status, 200);
            http.assert_sent_count(2);
            // The dead node is now skipped, so each further request is a single call.
            for _ in 0..3 {
                assert_eq!(elastic.send(get()).await.expect("live").status, 200);
            }
            http.assert_sent_count(5);
            http.assert_sent(|request| request.url().contains("live.test"));
        })
        .await;
}

#[tokio::test]
async fn every_node_dead_is_no_alive_nodes_with_a_cause_per_node() {
    app()
        .scope(async || {
            let _http = client::fake().with("*", client::failed_connection());
            let error = ElasticClient::new(&config(&["http://a.test:9200", "http://b.test:9200"], 3))
                .send(get())
                .await
                .unwrap_err();
            let Error::NoAliveNodes { operation, causes } = error else { panic!("{error}") };
            assert_eq!(operation, "search");
            assert_eq!(causes.len(), 2);
        })
        .await;
}
