pub mod journey;
pub mod places;
pub mod service_journey;
pub mod stops;
pub mod transit;

use crate::entur::EnturClient;
use axum::Router;

pub fn api_router(entur: EnturClient) -> Router {
    Router::new()
        .merge(stops::router())
        .merge(places::router())
        .merge(transit::router())
        .merge(journey::router())
        .merge(service_journey::router())
        .merge(crate::london::router())
        .layer(axum::Extension(std::sync::Arc::new(
            crate::london::London::new(),
        )))
        .with_state(entur)
}
