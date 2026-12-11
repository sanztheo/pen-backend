//! Shared application state for the HTTP server.

use std::sync::Arc;

use pen_core::ai::ProviderRegistry;
use pen_core::auth::Authenticator;
use pen_core::config::Config;
use pen_core::db::Db;
use pen_core::redis::RedisStore;

#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<AppStateInner>,
}

pub struct AppStateInner {
    pub config: Config,
    pub db: Db,
    pub redis: RedisStore,
    pub auth: Authenticator,
    pub ai: ProviderRegistry,
    pub http: reqwest::Client,
    pub ws: crate::ws::WsHub,
}

impl AppState {
    pub async fn bootstrap(config: Config) -> anyhow::Result<Self> {
        let db = Db::connect(&config.database_url, &config.embedding_database_url).await?;
        let redis = RedisStore::connect(&config.redis_url).await?;
        let auth = Authenticator::new(&config);
        let ai = ProviderRegistry::from_config(&config);
        Ok(Self {
            inner: Arc::new(AppStateInner {
                config,
                db,
                redis,
                auth,
                ai,
                http: reqwest::Client::new(),
                ws: crate::ws::WsHub::default(),
            }),
        })
    }

    pub fn config(&self) -> &Config {
        &self.inner.config
    }
    pub fn db(&self) -> &Db {
        &self.inner.db
    }
    pub fn redis(&self) -> &RedisStore {
        &self.inner.redis
    }
    pub fn auth(&self) -> &Authenticator {
        &self.inner.auth
    }
}
