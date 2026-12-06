//! Unlucky Strike web server (replaces the Django project in src/unluckystrike).

pub mod app;
pub mod auth;
pub mod catalog;
pub mod config;
pub mod handlers;
pub mod jobs;
pub mod routes;
pub mod sysinfo;
pub mod templates;
pub mod util;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::DefaultBodyLimit;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn connect(config: &config::Config) -> anyhow::Result<PgPool> {
    Ok(PgPoolOptions::new().max_connections(8).acquire_timeout(std::time::Duration::from_secs(10)).connect(&config.database_url).await?)
}

pub fn state(config: config::Config, db: PgPool) -> app::Shared {
    let env = templates::build_env(&config);
    Arc::new(app::AppState { http: jobs::http_client(), env, db, config, dart_cache: Mutex::new(None) })
}

pub fn router(state: app::Shared) -> Router {
    let mut router = Router::new();
    if state.config.serve_files {
        router = router
            .nest_service("/static", ServeDir::new(state.config.static_dir.clone()))
            .nest_service("/media", ServeDir::new(state.config.media_dir.clone()));
    }
    router.fallback(app::dispatch).layer(DefaultBodyLimit::max(app::MAX_UPLOAD_BYTES)).layer(TraceLayer::new_for_http()).with_state(state)
}

/// Install the ring crypto provider for rustls (outgoing HTTPS).
#[allow(deprecated)]
pub fn init_tls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}
