use anyhow::Result;
use clap::{Parser, Subcommand};
#[derive(Parser)]
#[command(name = "syntar", version)]
struct Cli {
    #[arg(
        long,
        default_value = "https://portal.syntar.net",
        env = "SYNTAR_PORTAL"
    )]
    portal: String,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Status,
    Pricing,
    Connect {
        #[arg(long, default_value = "/etc/syntar/agent.json")]
        config: String,
    },
}
#[tokio::main]
async fn main() -> Result<()> {
    let c = Cli::parse();
    match c.command {
        Command::Connect { config } => {
            let status = std::process::Command::new("syntar-agent")
                .args(["--config", &config, "connect"])
                .status()?;
            anyhow::ensure!(status.success(), "Agent enrollment failed");
        }
        Command::Status => request(&c.portal, "/healthz").await?,
        Command::Pricing => request(&c.portal, "/api/pricing").await?,
    }
    Ok(())
}
async fn request(portal: &str, path: &str) -> Result<()> {
    let v: serde_json::Value = reqwest::Client::new()
        .get(format!("{}{path}", portal.trim_end_matches('/')))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    println!("{}", serde_json::to_string_pretty(&v)?);
    Ok(())
}
