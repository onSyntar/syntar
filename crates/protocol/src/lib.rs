//! Versioned, deliberately narrow protocol. No arbitrary shell or image strings from tenants.
use serde::{Deserialize, Serialize};
use uuid::Uuid;
pub const PROTOCOL_VERSION: u32 = 1;
pub const PORT_MIN: u16 = 30000;
pub const PORT_MAX: u16 = 39999;
pub const MAX_LOG_BYTES: usize = 32_768;
pub const AGENT_TOKEN_HEX_LEN: usize = 64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Capacity {
    pub ram_mib: i64,
    pub threads: i64,
    pub disk_mib: i64,
}
impl Capacity {
    pub fn valid(self) -> bool {
        self.ram_mib >= 0 && self.threads >= 0 && self.disk_mib >= 0
    }
    pub fn fits(self, available: Self) -> bool {
        self.valid()
            && self.ram_mib <= available.ram_mib
            && self.threads <= available.threads
            && self.disk_mib <= available.disk_mib
    }
    pub fn game_valid(self) -> bool {
        (2048..=65536).contains(&self.ram_mib)
            && (1..=32).contains(&self.threads)
            && (10240..=1_048_576).contains(&self.disk_mib)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inventory {
    pub protocol: u32,
    pub cpu_name: String,
    pub os: String,
    pub physical: Capacity,
    pub docker: bool,
    pub supported_eggs: Vec<String>,
    pub bind_address: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Enrollment {
    pub code: String,
    pub inventory: Inventory,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrollmentResult {
    pub node_id: Uuid,
    pub token: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialRotation {
    pub new_token: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialRotationResult {
    pub rotated: bool,
    pub expires_in_seconds: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSpec {
    pub instance_id: Uuid,
    pub egg: String,
    pub capacity: Capacity,
    pub port: u16,
    pub eula: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Create { spec: GameSpec },
    Start,
    Stop,
    Restart,
    Delete,
    Logs,
    Console { command: String },
    ReadProperties,
    WriteProperties { properties: String },
}
impl Action {
    pub fn destructive(&self) -> bool {
        matches!(self, Self::Delete)
    }
    pub fn retry_safe(&self) -> bool {
        !matches!(self, Self::Console { .. } | Self::Restart)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: Uuid,
    pub instance_id: Uuid,
    pub action: Action,
    pub lease: Uuid,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobResult {
    pub job_id: Uuid,
    pub lease: Uuid,
    pub success: bool,
    pub output: String,
    pub observed: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaseRenewal {
    pub job_id: Uuid,
    pub lease: Uuid,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaseRenewalResult {
    pub renewed: bool,
    pub lease_seconds: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heartbeat {
    pub inventory: Inventory,
    pub cpu_percent: f32,
    pub used_ram_mib: u64,
    pub free_disk_mib: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Egg {
    pub id: String,
    pub name: String,
    pub family: String,
    pub upstream: String,
    pub status: String,
    pub runtime: Option<String>,
    pub version: Option<String>,
    pub protocol: String,
    pub internal_port: u16,
    pub minimum_ram_mib: i64,
    pub notes: String,
}
pub fn valid_console(s: &str) -> bool {
    !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capacity_checks_every_dimension() {
        let a = Capacity {
            ram_mib: 4096,
            threads: 2,
            disk_mib: 20_480,
        };
        assert!(a.fits(a));
        assert!(!Capacity { threads: 3, ..a }.fits(a));
        assert!(!Capacity { ram_mib: -1, ..a }.fits(a));
    }
    #[test]
    fn retry_policy() {
        assert!(
            !Action::Console {
                command: "list".into()
            }
            .retry_safe()
        );
        assert!(Action::Delete.retry_safe());
    }
    #[test]
    fn command_validation() {
        assert!(valid_console("list"));
        assert!(!valid_console("list\nstop"));
    }
}
