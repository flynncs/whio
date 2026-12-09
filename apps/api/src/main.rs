#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    whio_api::startup::run().await
}
