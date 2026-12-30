#[cfg(windows)]
mod server;
#[cfg(windows)]
mod clients;
#[cfg(windows)]
mod catalog;

#[cfg(windows)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rmcp::ServiceExt;

    let service = server::Server::new().serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("cg-mcp requires Windows named pipes");
    std::process::ExitCode::FAILURE
}
