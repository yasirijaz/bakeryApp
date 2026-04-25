mod auth;
mod db;
mod error;
mod handlers;
mod state;

use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use axum::Router;
use state::AppState;
use std::net::SocketAddr;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "bakery_sync_api=info,tower_http=info,axum=info".into());
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set (see services/sync-api/.env.example)");
    let listen = std::env::var("LISTEN").unwrap_or_else(|_| "0.0.0.0:3847".to_string());
    let addr: SocketAddr = listen.parse().expect("invalid LISTEN address");

    let pool = db::connect(&database_url)
        .await
        .expect("database connection and migrations");
    let st = AppState { pool: pool };

    let app = Router::new()
        .route("/health", get(handlers::health_state))
        .route("/v1/bootstrap", post(handlers::bootstrap))
        .route("/v1/whoami", get(handlers::whoami))
        .route(
            "/v1/branches",
            get(handlers::list_branches).post(handlers::create_branch),
        )
        .route("/v1/sync/sales-daily", post(handlers::sync_sales_daily))
        .route("/v1/tenant/summary", get(handlers::tenant_summary))
        .with_state(st.clone())
        .layer(from_fn_with_state(st, handlers::require_auth))
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive());

    tracing::info!("listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
