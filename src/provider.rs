//! The service provider that registers the `elasticsearch` search driver.

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::search::Drivers;

use crate::config::ElasticsearchConfig;
use crate::engine::ElasticEngine;

/// The name `SEARCH_ENGINE` selects: `SEARCH_ENGINE=elasticsearch`.
pub const DRIVER: &str = "elasticsearch";

/// Register the driver on the application's search drivers (what `app.search()` returns).
///
/// The factory reads, in order: settings given with `EngineConfig::custom("elasticsearch").settings(..)`, `config`
/// when passed here, and the `ElasticsearchConfig` section of the application (the environment by default).
pub fn extend(drivers: &mut Drivers, config: Option<ElasticsearchConfig>) {
    drivers.extend(DRIVER, move |app, definition| {
        let explicit = definition.settings::<ElasticsearchConfig>().ok().cloned();
        let config = explicit
            .or_else(|| config.clone())
            .unwrap_or_else(|| app.config().section::<ElasticsearchConfig>().clone());
        async move { Ok(ElasticEngine::new(config)) }
    });
}

/// Registers the `elasticsearch` driver and the [`ElasticsearchConfig`] section read from the environment.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_search_elasticsearch::ElasticsearchServiceProvider);
/// });
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct ElasticsearchServiceProvider;

impl ServiceProvider for ElasticsearchServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.set(ElasticsearchConfig::from_env(env));
    }

    fn register(&self, app: &mut Registrar) {
        extend(app.search(), None);
    }
}
