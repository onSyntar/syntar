use super::*;
use std::process::Stdio;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};
const LABEL: &str = "io.syntar.instance";
const MAX_CAPTURE: usize = 131_072;
fn name(id: Uuid) -> String {
    format!("syntar-{id}")
}
fn volume(id: Uuid) -> String {
    format!("syntar-data-{id}")
}
fn clip(s: &str) -> String {
    if s.len() <= MAX_LOG_BYTES {
        return s.into();
    }
    let mut p = s.len() - MAX_LOG_BYTES;
    while !s.is_char_boundary(p) {
        p += 1
    }
    s[p..].into()
}
async fn read_bounded(mut r: impl tokio::io::AsyncRead + Unpin) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut b = [0u8; 4096];
    loop {
        let n = r.read(&mut b).await?;
        if n == 0 {
            break;
        }
        if out.len() + n > MAX_CAPTURE {
            let drop = out.len() + n - MAX_CAPTURE;
            out.drain(..drop);
        }
        out.extend_from_slice(&b[..n]);
    }
    Ok(out)
}
async fn docker(args: &[String], input: Option<&[u8]>) -> Result<String> {
    let mut c = Command::new("docker");
    c.args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = c.spawn().context("Docker unavailable")?;
    let stdout = child.stdout.take().context("stdout")?;
    let stderr = child.stderr.take().context("stderr")?;
    let future = async {
        if let Some(data) = input {
            let mut w = child.stdin.take().context("stdin")?;
            w.write_all(data).await?;
            w.shutdown().await?;
        }
        let (status, out, err) = tokio::try_join!(
            async { Ok::<_, anyhow::Error>(child.wait().await?) },
            read_bounded(stdout),
            read_bounded(stderr)
        )?;
        let mut result = String::from_utf8_lossy(&out).into_owned();
        if !err.is_empty() {
            result.push_str(&String::from_utf8_lossy(&err));
        }
        if !status.success() {
            bail!("Docker operation failed: {}", clip(&result))
        }
        Ok(clip(&result))
    };
    tokio::time::timeout(Duration::from_secs(180), future)
        .await
        .context("Docker operation timed out")?
}
fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}
async fn call(v: &[&str]) -> Result<String> {
    docker(&args(v), None).await
}
pub async fn docker_ok(c: &Config) -> bool {
    call(&["info", "--format", "{{.DockerRootDir}}"])
        .await
        .is_ok_and(|root| Path::new(root.trim()).starts_with(&c.data_filesystem))
        && call(&["image", "inspect", &c.image, "--format", "{{.Id}}"])
            .await
            .is_ok()
}
// Listing by exact name first distinguishes absence from Docker failures. Never interpret failed inspect as absence.
async fn container_exists(id: Uuid) -> Result<bool> {
    let n = name(id);
    let list = call(&[
        "ps",
        "-a",
        "--filter",
        &format!("name=^/{n}$"),
        "--format",
        "{{.Names}}",
    ])
    .await?;
    if !list.lines().any(|x| x.trim() == n) {
        return Ok(false);
    }
    let owner = call(&[
        "inspect",
        "--format",
        &format!("{{{{ index .Config.Labels \"{LABEL}\" }}}}"),
        &n,
    ])
    .await?;
    ensure!(
        owner.trim() == id.to_string(),
        "Container identity mismatch"
    );
    Ok(true)
}
async fn volume_exists(id: Uuid) -> Result<bool> {
    let n = volume(id);
    let list = call(&[
        "volume",
        "ls",
        "--filter",
        &format!("name=^{n}$"),
        "--format",
        "{{.Name}}",
    ])
    .await?;
    if !list.lines().any(|x| x.trim() == n) {
        return Ok(false);
    }
    let owner = call(&[
        "volume",
        "inspect",
        "--format",
        &format!("{{{{ index .Labels \"{LABEL}\" }}}}"),
        &n,
    ])
    .await?;
    ensure!(owner.trim() == id.to_string(), "Volume identity mismatch");
    Ok(true)
}
async fn observed(id: Uuid) -> Result<String> {
    ensure!(container_exists(id).await?, "Container missing");
    let s = call(&["inspect", "--format", "{{.State.Running}}", &name(id)]).await?;
    match s.trim() {
        "true" => Ok("running".into()),
        "false" => Ok("stopped".into()),
        _ => bail!("Unexpected runtime state"),
    }
}
fn spec_path(c: &Config, id: Uuid) -> PathBuf {
    c.state_dir.join(format!("spec-{id}.json"))
}
fn all_specs(c: &Config) -> Result<Vec<GameSpec>> {
    let mut v = vec![];
    for e in std::fs::read_dir(&c.state_dir)? {
        let e = e?;
        if e.file_name().to_string_lossy().starts_with("spec-")
            && e.path().extension().is_some_and(|x| x == "json")
        {
            v.push(read(&e.path())?);
        }
    }
    Ok(v)
}
async fn create(c: &Config, id: Uuid, spec: &GameSpec) -> Result<(String, Option<String>)> {
    ensure!(
        spec.instance_id == id
            && spec.egg == "minecraft-java-vanilla"
            && spec.eula
            && spec.capacity.game_valid()
            && (PORT_MIN..=PORT_MAX).contains(&spec.port),
        "Unsupported workload specification"
    );
    ensure!(
        c.allow_unenforced_disk,
        "Disk quota not enforced; pilot runtime disabled locally"
    );
    let hb = inventory(c).await?;
    ensure!(
        hb.inventory.supported_eggs.contains(&spec.egg),
        "Locally approved runtime unavailable"
    );
    let mut cap = spec.capacity;
    let p = spec_path(c, id);
    if p.exists() {
        let existing: GameSpec = read(&p)?;
        ensure!(
            serde_json::to_value(existing)? == serde_json::to_value(spec)?,
            "Conflicting local specification"
        );
    }
    for x in all_specs(c)?.into_iter().filter(|x| x.instance_id != id) {
        cap.ram_mib = cap
            .ram_mib
            .checked_add(x.capacity.ram_mib)
            .context("RAM overflow")?;
        cap.threads = cap
            .threads
            .checked_add(x.capacity.threads)
            .context("CPU overflow")?;
        cap.disk_mib = cap
            .disk_mib
            .checked_add(x.capacity.disk_mib)
            .context("disk overflow")?;
        ensure!(x.port != spec.port, "Local port already reserved");
    }
    ensure!(
        cap.fits(hb.inventory.physical),
        "Local authorized inventory exhausted"
    );
    ensure!(
        hb.free_disk_mib >= spec.capacity.disk_mib as u64 || p.exists(),
        "Insufficient free disk space"
    );
    if !p.exists() {
        write_private(&p, spec)?;
    }
    let n = name(id);
    let vol = volume(id);
    if !volume_exists(id).await? {
        call(&[
            "volume",
            "create",
            "--label",
            &format!("{LABEL}={id}"),
            &vol,
        ])
        .await?;
    }
    if container_exists(id).await? {
        call(&["start", &n]).await?;
        return Ok((
            "Existing container reconciled".into(),
            Some(observed(id).await?),
        ));
    }
    let memory = format!("{}m", spec.capacity.ram_mib);
    let heap = format!("{}M", spec.capacity.ram_mib - 512);
    let cpus = spec.capacity.threads.to_string();
    let bind = match c.bind_address {
        IpAddr::V4(x) => x.to_string(),
        IpAddr::V6(x) => format!("[{x}]"),
    };
    let port = format!("{bind}:{}:25565/tcp", spec.port);
    let label = format!("{LABEL}={id}");
    let mount = format!("{vol}:/data");
    let heap_env = format!("MEMORY={heap}");
    let cmd = args(&[
        "run",
        "-d",
        "--pull=never",
        "--name",
        &n,
        "--label",
        &label,
        "--memory",
        &memory,
        "--memory-swap",
        &memory,
        "--cpus",
        &cpus,
        "--pids-limit",
        "512",
        "--security-opt",
        "no-new-privileges:true",
        "--cap-drop",
        "ALL",
        "--cap-add",
        "CHOWN",
        "--cap-add",
        "SETUID",
        "--cap-add",
        "SETGID",
        "--cap-add",
        "DAC_OVERRIDE",
        "--cap-add",
        "FOWNER",
        "--restart",
        "unless-stopped",
        "--log-driver",
        "json-file",
        "--log-opt",
        "max-size=5m",
        "--log-opt",
        "max-file=2",
        "-p",
        &port,
        "-v",
        &mount,
        "-e",
        "EULA=TRUE",
        "-e",
        "TYPE=VANILLA",
        "-e",
        "VERSION=1.21.4",
        "-e",
        &heap_env,
        "-e",
        "ENABLE_RCON=true",
        "-e",
        "ONLINE_MODE=TRUE",
        &c.image,
    ]);
    // The image supplies its internal RCON password; do not publish the RCON port or expose credentials.
    let mut cmd = cmd;
    // Random UUID v4 pair; no tenant-controlled command-line flags.
    let password = format!(
        "RCON_PASSWORD={}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let last = cmd.len() - 1;
    cmd.splice(last..last, ["-e".to_string(), password]);
    docker(&cmd, None).await?;
    Ok((
        "Container created; game startup may still be in progress".into(),
        Some(observed(id).await?),
    ))
}
async fn remove(c: &Config, id: Uuid) -> Result<(String, Option<String>)> {
    let n = name(id);
    if !spec_path(c, id).exists() {
        ensure!(
            !container_exists(id).await? && !volume_exists(id).await?,
            "Local specification missing; operator reconciliation required"
        );
        return Ok(("Instance already absent".into(), Some("deleted".into())));
    }
    if container_exists(id).await? {
        if observed(id).await? == "running" {
            call(&["stop", "-t", "90", &n]).await?;
        }
        call(&["rm", &n]).await?;
    }
    if volume_exists(id).await? {
        call(&["volume", "rm", &volume(id)]).await?;
    }
    ensure!(
        !container_exists(id).await? && !volume_exists(id).await?,
        "Deletion not confirmed"
    );
    let p = spec_path(c, id);
    if p.exists() {
        std::fs::remove_file(p)?;
    }
    Ok((
        "Container and data volume removed".into(),
        Some("deleted".into()),
    ))
}
const KEYS: &[&str] = &[
    "motd",
    "difficulty",
    "gamemode",
    "max-players",
    "view-distance",
    "simulation-distance",
    "pvp",
    "spawn-protection",
    "white-list",
    "enable-command-block",
    "allow-flight",
];
fn filtered_properties(raw: &str) -> String {
    raw.lines()
        .filter(|l| l.split_once('=').is_some_and(|(k, _)| KEYS.contains(&k)))
        .collect::<Vec<_>>()
        .join("\n")
}
fn checked_properties(raw: &str) -> Result<String> {
    ensure!(raw.len() <= 4096, "Settings too large");
    let mut seen = std::collections::BTreeSet::new();
    let mut out = String::new();
    for l in raw.lines() {
        if l.trim().is_empty() {
            continue;
        }
        let (k, v) = l.split_once('=').context("Expected key=value")?;
        ensure!(
            KEYS.contains(&k)
                && seen.insert(k)
                && v.len() <= 160
                && !v.chars().any(|c| c.is_control() || c == '\\'),
            "Invalid or duplicate setting"
        );
        let ok = match k {
            "motd" => true,
            "difficulty" => ["peaceful", "easy", "normal", "hard"].contains(&v),
            "gamemode" => ["survival", "creative", "adventure", "spectator"].contains(&v),
            "max-players" => v.parse::<u32>().is_ok_and(|x| (1..=100).contains(&x)),
            "view-distance" | "simulation-distance" => {
                v.parse::<u32>().is_ok_and(|x| (2..=16).contains(&x))
            }
            "spawn-protection" => v.parse::<u32>().is_ok_and(|x| x <= 64),
            _ => ["true", "false"].contains(&v),
        };
        ensure!(ok, "Unsupported setting value");
        out.push_str(k);
        out.push('=');
        out.push_str(v);
        out.push('\n');
    }
    ensure!(!out.is_empty(), "No settings supplied");
    Ok(out)
}
async fn perform(c: &Config, j: &Job) -> Result<(String, Option<String>)> {
    let id = j.instance_id;
    let n = name(id);
    match &j.action {
        Action::Create { spec } => create(c, id, spec).await,
        Action::Delete => remove(c, id).await,
        other => {
            ensure!(
                spec_path(c, id).exists() && container_exists(id).await?,
                "Managed instance not found"
            );
            match other {
                Action::Start => {
                    call(&["start", &n]).await?;
                    Ok(("Start requested".into(), Some(observed(id).await?)))
                }
                Action::Stop => {
                    call(&["stop", "-t", "90", &n]).await?;
                    Ok(("Stopped".into(), Some(observed(id).await?)))
                }
                Action::Restart => {
                    call(&["restart", "-t", "90", &n]).await?;
                    Ok(("Restarted".into(), Some(observed(id).await?)))
                }
                Action::Logs => Ok((
                    call(&["logs", "--tail", "100", &n]).await?,
                    Some(observed(id).await?),
                )),
                Action::Console { command } => {
                    ensure!(valid_console(command), "Invalid console input");
                    Ok((call(&["exec", &n, "rcon-cli", command]).await?, None))
                }
                Action::ReadProperties => {
                    let raw = call(&["exec", &n, "cat", "/data/server.properties"]).await?;
                    Ok((filtered_properties(&raw), None))
                }
                Action::WriteProperties { properties } => {
                    let input = checked_properties(properties)?;
                    // Static script; tenant values arrive only as data over stdin. No host mounts or arbitrary file paths.
                    let script = "set -eu; umask 077; cd /data; test -f server.properties; test ! -L server.properties; patch=$(mktemp /tmp/syntar-patch.XXXXXX); out=$(mktemp /data/.syntar-props.XXXXXX); trap 'rm -f \"$patch\" \"$out\"' EXIT; cat > \"$patch\"; awk 'NR==FNR { i=index($0,\"=\"); k=substr($0,1,i-1); v[k]=$0; next } { i=index($0,\"=\"); k=substr($0,1,i-1); if(k in v){print v[k]; delete v[k]}else{print} } END{for(k in v)print v[k]}' \"$patch\" server.properties > \"$out\"; mv -f \"$out\" server.properties";
                    docker(
                        &args(&["exec", "-i", "--user", "1000:1000", &n, "sh", "-c", script]),
                        Some(input.as_bytes()),
                    )
                    .await?;
                    Ok((
                        "Settings saved. Restart the game server to apply them.".into(),
                        None,
                    ))
                }
                _ => bail!("Unsupported operation"),
            }
        }
    }
}
pub async fn execute(c: &Config, j: &Job) -> JobResult {
    let result = tokio::time::timeout(Duration::from_secs(600), perform(c, j)).await;
    match result {
        Ok(Ok((output, observed))) => JobResult {
            job_id: j.id,
            lease: j.lease,
            success: true,
            output: clip(&output),
            observed,
        },
        Ok(Err(e)) => JobResult {
            job_id: j.id,
            lease: j.lease,
            success: false,
            output: clip(&e.to_string()),
            observed: None,
        },
        Err(_) => JobResult {
            job_id: j.id,
            lease: j.lease,
            success: false,
            output: "Operation timed out; inspect local state before retrying".into(),
            observed: None,
        },
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn properties_allowlist() {
        assert!(checked_properties("motd=Hello\npvp=false").is_ok());
        assert!(checked_properties("rcon.password=abc").is_err());
        assert!(checked_properties("max-players=1000").is_err());
        assert!(!filtered_properties("rcon.password=abc\nmotd=hi").contains("abc"));
    }
}
