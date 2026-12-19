mod auth;
mod error;
mod routes;
mod state;

use std::net::SocketAddr;

use axum::{routing::get, Json, Router};
use sqlx::mysql::MySqlPoolOptions;
use tower_http::{
    cors::{Any, CorsLayer},
    services::ServeDir,
    trace::TraceLayer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::state::AppState;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "fortal_api=debug,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set (e.g. mysql://user:pass@127.0.0.1:3306/db)");
    let jwt_secret = std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "fortal-delivery-dev-secret-change-in-prod".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3001);

    let db = MySqlPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .expect("Falha ao conectar no MySQL/MariaDB");

    tracing::info!("Conectado ao banco MySQL/MariaDB com sucesso");

    let state = AppState { db: db.clone(), jwt_secret };

    // Inicia polling em segundo plano do iFood (a cada 30s) para lojas ativas
    routes::payment_gateway::spawn_payment_reconciler(db.clone());
    routes::ifood::spawn_ifood_poller(db);

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route(
            "/api/health",
            get(|| async { Json(serde_json::json!({ "status": "ok", "service": "fortal-api" })) }),
        )
        .nest("/api/auth", routes::auth::router())
        .nest(
            "/api/admin",
            routes::orders::router()
                .merge(routes::menu::router())
                .merge(routes::dashboard::router())
                .merge(routes::cadastros::router())
                .merge(routes::reports_settings::router())
                .merge(routes::access::router())
                .merge(routes::ifood::router())
                .merge(routes::payment_gateway::admin_router())
                .merge(routes::chatbot::admin_router())
                .merge(routes::engagement::admin_router())
                .merge(routes::cash_register::router()),
        )
        .nest(
            "/api/public",
            routes::public::router()
                .merge(routes::payment_gateway::public_router())
                .merge(routes::chatbot::public_router())
                .merge(routes::engagement::public_router()),
        )
        .nest_service("/uploads", ServeDir::new("uploads"))
        .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!("Fortal API (Rust) ouvindo em http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Falha ao abrir porta");
    axum::serve(listener, app).await.expect("Erro no servidor");
}
