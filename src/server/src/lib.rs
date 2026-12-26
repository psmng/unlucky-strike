//! Unlucky Strike web server (replaces the Django project in src/unluckystrike).

pub mod app;
pub mod auth;
pub mod catalog;
pub mod cdcode;
pub mod config;
pub mod econ_calendar;
pub mod econ_results;
pub mod freshness;
pub mod fx;
pub mod ganji;
pub mod handlers;
pub mod holidays;
pub mod jobs;
pub mod lotto;
pub mod lunar;
pub mod photometa;
pub mod post_html;
pub mod routes;
pub mod saju;
pub mod salary;
pub mod solar_terms;
pub mod sysinfo;
pub mod templates;
pub mod thumbs;
pub mod util;
pub mod world;

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Errors that mean "not up yet": connection refused or reset, DNS (the db
/// container is not on the network yet), or Postgres still starting (57P03).
fn db_starting(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut => true,
        sqlx::Error::Database(e) => e.code().as_deref() == Some("57P03"),
        _ => false,
    }
}

/// Which process a database pool is for; sets its size and time limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbRole {
    /// The web server: pages read small, indexed slices, so a statement still
    /// running after 15 s is a bug or a lock; it is cancelled instead of
    /// holding a connection and a CPU core while visitors wait.
    Web,
    /// The scheduler and `sync-*` commands: a few jobs at once (their lock
    /// connections are taken out of the pool), a longer wait for a
    /// connection, and 10 minutes per statement.
    /// Sorts get 32 MB: the nationwide 전세가율 query sorted ~30 MB on disk
    /// (the SD card) with the 8 MB server default.
    Jobs,
    /// `migrate` and other one-off commands: no statement limit.
    Admin,
}

pub async fn connect(config: &config::Config) -> anyhow::Result<PgPool> {
    connect_as(config, DbRole::Web).await
}

/// Open a pool, waiting up to about three minutes for the database: after a
/// reboot or `up -d` the db container may still be starting, and exiting at
/// once only makes Docker restart the process in a loop.
pub async fn connect_as(config: &config::Config, role: DbRole) -> anyhow::Result<PgPool> {
    use std::time::Duration;
    let (max, acquire, statement_timeout) = match role {
        DbRole::Web => (8, 10, "15s"),
        DbRole::Jobs => (8, 60, "10min"),
        DbRole::Admin => (4, 30, "0"),
    };
    let mut options = config
        .database_url
        .parse::<PgConnectOptions>()?
        .application_name(match role {
            DbRole::Web => "web",
            DbRole::Jobs => "scheduler",
            DbRole::Admin => "admin",
        })
        .options([("statement_timeout", statement_timeout)]);
    if role == DbRole::Jobs {
        options = options.options([("work_mem", "32MB")]);
    }
    let pool = PgPoolOptions::new().max_connections(max).acquire_timeout(Duration::from_secs(acquire));
    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    loop {
        match pool.clone().connect_with(options.clone()).await {
            Ok(db) => return Ok(db),
            Err(e) if std::time::Instant::now() < deadline && db_starting(&e) => {
                tracing::warn!("database not ready ({e}); retrying in 5 seconds");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Err(e) => return Err(e.into()),
        }
    }
}

pub fn state(config: config::Config, db: PgPool) -> app::Shared {
    let env = templates::build_env(&config);
    Arc::new(app::AppState { env, db, config })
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
