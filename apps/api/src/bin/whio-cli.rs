use whio_api::cli;
#[tokio::main]
async fn main() -> Result<(), crate::cli::CliError> {
    if let Ok(directive) = std::env::var("WHIO_LOG").or_else(|_| std::env::var("WHIO_LOG_LEVEL"))
        && !directive.trim().is_empty()
    {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new(directive))
            .with_writer(std::io::stderr)
            .try_init();
    }
    crate::cli::run().await
}
