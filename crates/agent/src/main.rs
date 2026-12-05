//! Linux-only closed beta agent. Docker access is root-equivalent; only trusted single-tenant hosts.
mod runtime;
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};
use syntar_protocol::*;
use sysinfo::{Disks, System};
use tokio::time::sleep;
use uuid::Uuid;
#[derive(Parser)]
#[command(name = "syntar-agent", version)]
struct Args {
    #[arg(
        long,
        env = "SYNTAR_AGENT_CONFIG",
        default_value = "/etc/syntar/agent.json"
    )]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Inventory,
    Connect,
    Run,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    pub portal: String,
    pub state_dir: PathBuf,
    pub data_filesystem: PathBuf,
    pub bind_address: IpAddr,
    pub max_ram_mib: i64,
    pub max_threads: i64,
    pub max_disk_mib: i64,
    pub image: String,
    pub allow_unenforced_disk: bool,
    #[serde(default)]
    pub local_dev: bool,
}
#[derive(Clone, Serialize, Deserialize)]
struct Credentials {
    node_id: Uuid,
    token: String,
}
fn secure_dir(p: &Path) -> Result<()> {
    std::fs::create_dir_all(p)?;
    ensure!(
        !std::fs::symlink_metadata(p)?.file_type().is_symlink(),
        "state directory cannot be a symlink"
    );
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}
fn write_private<T: Serialize>(p: &Path, value: &T) -> Result<()> {
    let tmp = p.with_extension(format!("tmp-{}", Uuid::new_v4()));
    let f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    serde_json::to_writer(&f, value)?;
    f.sync_all()?;
    std::fs::rename(tmp, p)?;
    std::fs::File::open(p.parent().context("private file has no parent")?)?.sync_all()?;
    Ok(())
}
fn read<T: for<'a> Deserialize<'a>>(p: &Path) -> Result<T> {
    Ok(serde_json::from_reader(std::fs::File::open(p)?)?)
}
fn read_private<T: for<'a> Deserialize<'a>>(p: &Path) -> Result<T> {
    let metadata = std::fs::symlink_metadata(p)?;
    ensure!(
        metadata.file_type().is_file() && !metadata.file_type().is_symlink(),
        "private state must be a regular file"
    );
    ensure!(
        metadata.permissions().mode() & 0o077 == 0,
        "private state permissions must not allow group or other access"
    );
    read(p)
}
fn config(p: &Path) -> Result<Config> {
    let c: Config = read(p)?;
    ensure!(
        c.portal.starts_with("https://")
            || (c.local_dev
                && (c.portal.starts_with("http://127.0.0.1:")
                    || c.portal.starts_with("http://localhost:"))),
        "HTTPS required"
    );
    ensure!(
        !c.portal.ends_with('/'),
        "portal URL must not end with slash"
    );
    ensure!(
        c.state_dir.is_absolute() && c.data_filesystem.is_absolute(),
        "absolute paths required"
    );
    ensure!(
        c.max_ram_mib >= 0 && c.max_threads >= 0 && c.max_disk_mib >= 0,
        "invalid resource limits"
    );
    ensure!(
        c.image.starts_with("itzg/minecraft-server@sha256:")
            && c.image
                .split_once("@sha256:")
                .is_some_and(|(_, x)| x.len() == 64 && x.bytes().all(|b| b.is_ascii_hexdigit())),
        "Configure a locally reviewed immutable image digest"
    );
    secure_dir(&c.state_dir)?;
    Ok(c)
}
async fn inventory(c: &Config) -> Result<Heartbeat> {
    let mut s = System::new_all().context("system inventory unavailable")?;
    s.refresh_cpu_all();
    sleep(Duration::from_millis(250)).await;
    s.refresh_cpu_all();
    s.refresh_memory();
    let disks = Disks::new_with_refreshed_list().context("disk inventory unavailable")?;
    let disk = disks
        .iter()
        .filter(|d| c.data_filesystem.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .context("data filesystem not found")?;
    let physical = Capacity {
        ram_mib: ((s.total_memory() / 1_048_576) as i64 - 4096)
            .max(0)
            .min(c.max_ram_mib),
        threads: (s.cpus().len() as i64 - 2).max(0).min(c.max_threads),
        disk_mib: ((disk.total_space() / 1_048_576) as i64 * 85 / 100).min(c.max_disk_mib),
    };
    let docker = runtime::docker_ok(c).await;
    let supported_eggs = if docker && c.allow_unenforced_disk {
        vec!["minecraft-java-vanilla".into()]
    } else {
        vec![]
    };
    Ok(Heartbeat {
        inventory: Inventory {
            protocol: PROTOCOL_VERSION,
            cpu_name: s
                .cpus()
                .first()
                .map(|x| x.brand().to_owned())
                .unwrap_or("Linux machine".into()),
            os: System::long_os_version().unwrap_or("Linux".into()),
            physical,
            docker,
            supported_eggs,
            bind_address: c.bind_address.to_string(),
        },
        cpu_percent: s.global_cpu_usage().clamp(0.0, 100.0),
        used_ram_mib: s.used_memory() / 1_048_576,
        free_disk_mib: disk.available_space() / 1_048_576,
    })
}
async fn post<T: Serialize, R: for<'a> Deserialize<'a>>(
    client: &reqwest::Client,
    c: &Config,
    token: Option<&str>,
    path: &str,
    data: &T,
) -> Result<R> {
    let mut r = client.post(format!("{}{path}", c.portal)).json(data);
    if let Some(t) = token {
        r = r.bearer_auth(t)
    }
    let response = r.send().await?;
    if !response.status().is_success() {
        bail!("Portal returned {} for {path}", response.status())
    }
    Ok(response.json().await?)
}
async fn connect(c: &Config, client: &reqwest::Client) -> Result<()> {
    let p = c.state_dir.join("credentials.json");
    ensure!(
        !p.exists(),
        "Already enrolled. Disconnect existing node before removing local credentials."
    );
    eprintln!("Enter the single-use enrollment code from Portal (input is not echoed):");
    let code = read_code()?;
    let inv = inventory(c).await?;
    let result: EnrollmentResult = post(
        client,
        c,
        None,
        "/api/agent/enroll",
        &Enrollment {
            code,
            inventory: inv.inventory,
        },
    )
    .await?;
    write_private(
        &p,
        &Credentials {
            node_id: result.node_id,
            token: result.token,
        },
    )?;
    println!(
        "Connected node {}. Configure authorized resources in Portal.",
        result.node_id
    );
    Ok(())
}
fn agent_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
async fn request_credential_rotation(
    c: &Config,
    client: &reqwest::Client,
    token: &str,
    replacement: &CredentialRotation,
) -> Result<CredentialRotationResult> {
    post(
        client,
        c,
        Some(token),
        "/api/agent/credentials/rotate",
        replacement,
    )
    .await
}
async fn rotate_credential(
    c: &Config,
    client: &reqwest::Client,
    credentials: &mut Credentials,
) -> Result<()> {
    let pending_path = c.state_dir.join("pending-credential-rotation.json");
    let resumed = pending_path.exists();
    let replacement = if resumed {
        read_private::<CredentialRotation>(&pending_path)?
    } else {
        let pending = CredentialRotation {
            new_token: agent_token(),
        };
        write_private(&pending_path, &pending)?;
        pending
    };
    let response = if resumed {
        match request_credential_rotation(c, client, &replacement.new_token, &replacement).await {
            Ok(result) => result,
            Err(_) => {
                request_credential_rotation(c, client, &credentials.token, &replacement).await?
            }
        }
    } else {
        request_credential_rotation(c, client, &credentials.token, &replacement).await?
    };
    ensure!(
        response.expires_in_seconds >= 24 * 60 * 60,
        "Portal returned an unsafe credential lifetime"
    );
    credentials.token.clone_from(&replacement.new_token);
    write_private(&c.state_dir.join("credentials.json"), credentials)?;
    std::fs::remove_file(&pending_path)?;
    std::fs::File::open(&c.state_dir)?.sync_all()?;
    Ok(())
}
async fn execute_with_lease_renewal(
    c: &Config,
    client: &reqwest::Client,
    credentials: &Credentials,
    job: &Job,
) -> JobResult {
    let mut execution = Box::pin(runtime::execute(c, job));
    loop {
        tokio::select! {
            result = &mut execution => return result,
            _ = sleep(Duration::from_secs(5 * 60)) => {
                let renewal = LeaseRenewal { job_id: job.id, lease: job.lease };
                match post::<_, LeaseRenewalResult>(
                    client,
                    c,
                    Some(&credentials.token),
                    "/api/agent/renew",
                    &renewal,
                ).await {
                    Ok(result) if result.renewed && result.lease_seconds >= 5 * 60 => {}
                    Ok(_) => tracing::warn!("Portal returned an unsafe lease renewal; work continues but completion may require reconciliation"),
                    Err(e) => tracing::warn!("lease renewal failed; work continues but completion may require reconciliation: {e}"),
                }
            }
        }
    }
}
fn read_code() -> Result<String> {
    let code = if let Ok(v) = std::env::var("SYNTAR_ENROLL_CODE") {
        v
    } else {
        rpassword::read_password()?
    };
    let code = code.trim().to_string();
    ensure!(
        code.len() == 64 && code.bytes().all(|x| x.is_ascii_hexdigit()),
        "invalid enrollment code"
    );
    Ok(code)
}
async fn run(c: &Config, client: &reqwest::Client) -> Result<()> {
    let mut credentials: Credentials = read_private(&c.state_dir.join("credentials.json"))?;
    // Prevent simultaneous agents on one host. flock is released on process exit (see systemd unit).
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(c.state_dir.join("agent.lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock).context("Another agent is running")?;
    let pending = c.state_dir.join("pending-result.json");
    let mut last_heartbeat = std::time::Instant::now() - Duration::from_secs(60);
    let mut last_rotation = std::time::Instant::now() - Duration::from_secs(24 * 60 * 60);
    loop {
        if last_rotation.elapsed() >= Duration::from_secs(24 * 60 * 60) {
            if let Err(e) = rotate_credential(c, client, &mut credentials).await {
                tracing::warn!("credential rotation failed; no work accepted: {e}");
                sleep(Duration::from_secs(5)).await;
                continue;
            }
            last_rotation = std::time::Instant::now();
        }
        if pending.exists() {
            let result: JobResult = read_private(&pending)?;
            match post::<_, serde_json::Value>(
                client,
                c,
                Some(&credentials.token),
                "/api/agent/complete",
                &result,
            )
            .await
            {
                Ok(_) => {
                    std::fs::remove_file(&pending)?;
                }
                Err(e) => {
                    tracing::warn!("result delivery failed; no additional work accepted: {e}");
                    sleep(Duration::from_secs(5)).await;
                    continue;
                }
            }
        }
        if last_heartbeat.elapsed() >= Duration::from_secs(20) {
            match inventory(c).await {
                Ok(inv) => {
                    if let Err(e) = post::<_, serde_json::Value>(
                        client,
                        c,
                        Some(&credentials.token),
                        "/api/agent/heartbeat",
                        &inv,
                    )
                    .await
                    {
                        tracing::warn!("heartbeat failed: {e}");
                        sleep(Duration::from_secs(5)).await;
                        continue;
                    }
                    last_heartbeat = std::time::Instant::now();
                }
                Err(e) => {
                    tracing::warn!("inventory failed: {e}");
                    sleep(Duration::from_secs(5)).await;
                    continue;
                }
            }
        }
        match post::<_, Option<Job>>(
            client,
            c,
            Some(&credentials.token),
            "/api/agent/claim",
            &serde_json::json!({}),
        )
        .await
        {
            Ok(Some(job)) => {
                let result = execute_with_lease_renewal(c, client, &credentials, &job).await;
                write_private(&pending, &result)?;
            }
            Ok(None) => sleep(Duration::from_secs(2)).await,
            Err(e) => {
                tracing::warn!("claim failed: {e}");
                sleep(Duration::from_secs(5)).await;
            }
        }
    }
}
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().init();
    let a = Args::parse();
    let c = config(&a.config)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    match a.command {
        Command::Inventory => println!("{}", serde_json::to_string_pretty(&inventory(&c).await?)?),
        Command::Connect => connect(&c, &client).await?,
        Command::Run => run(&c, &client).await?,
    }
    Ok(())
}
