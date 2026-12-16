pub mod assets;
pub mod auth;
pub mod dto;
pub mod error;
pub mod metrics;
pub mod openapi;
pub mod routes;
pub mod server;
pub mod state;

pub use error::{ApiError, ApiErrorBody};
pub use metrics::init_prometheus_recorder;
pub use openapi::ApiDoc;
pub use server::build_router;
pub use state::AppState;
