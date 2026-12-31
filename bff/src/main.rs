mod access;
mod athens;
mod profile;
mod entur;
mod london;
mod routes;
mod traffic;

use axum::{Router, routing::get};
use std::net::SocketAddr;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let port: u16 = std::env::var("LISTEN_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3001);

    let dist_dir =
        std::env::var("FRONTEND_DIST_DIR").unwrap_or_else(|_| "../frontend/dist".to_string());

    let entur_client = entur::EnturClient::new();

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let api_routes = routes::api_router(entur_client);

    let index = ServeFile::new(format!("{dist_dir}/index.html"));
    let frontend = ServeDir::new(&dist_dir).not_found_service(index.clone());

    let app = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .nest("/api", api_routes)
        // Direct links to the client router should also succeed on a fresh page load.
        .route_service("/search", index.clone())
        .route_service("/trip-type/{id}", index)
        .fallback_service(frontend)
        .layer(cors)
        .merge(access::router());

    let ip = std::env::var("LISTEN_IP")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(std::net::Ipv4Addr::UNSPECIFIED);
    let addr = SocketAddr::from((ip, port));
    tracing::info!("BFF listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
