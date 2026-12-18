use tracing_subscriber::EnvFilter;

/// Initializes tracing subscriber (human-readable or structured JSON for Loki/Grafana).
pub fn init_logging(json_logs: bool) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tonpay=debug,sqlx=warn"));

    if json_logs {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .with_current_span(false)
            .init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(true)
            .init();
    }
}
