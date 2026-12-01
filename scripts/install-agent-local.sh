#!/usr/bin/env bash
# Installs locally compiled, reviewed binaries only; no remote script execution.
set -euo pipefail
[[ $(id -u) == 0 ]] || { echo 'Run with sudo after reviewing this script.' >&2; exit 1; }
[[ $(uname -s) == Linux ]] || { echo 'Linux only' >&2; exit 1; }
root=$(cd "$(dirname "$0")/.." && pwd)
if [[ $# -ge 1 ]]; then
  bin=$1
elif [[ -x "$root/bin/syntar-agent" && -x "$root/bin/syntar" ]]; then
  bin="$root/bin"
else
  bin="$root/target/release"
fi
command -v docker >/dev/null || { echo 'Install Docker from its supported package repository first.' >&2; exit 1; }
getent group docker >/dev/null || { echo 'Docker group missing; configure Docker first.' >&2; exit 1; }
[[ -x "$bin/syntar-agent" && -x "$bin/syntar" ]] || { echo 'Build the Agent and CLI first.' >&2; exit 1; }
getent passwd syntar-agent >/dev/null || useradd --system --user-group --home-dir /var/lib/syntar-agent --shell /usr/sbin/nologin syntar-agent
usermod -aG docker syntar-agent
install -d -o syntar-agent -g syntar-agent -m 0700 /var/lib/syntar-agent
install -d -o root -g syntar-agent -m 0750 /etc/syntar
install -m 0755 "$bin/syntar-agent" /usr/local/bin/syntar-agent
install -m 0755 "$bin/syntar" /usr/local/bin/syntar
if [[ ! -f /etc/syntar/agent.json ]]; then install -o root -g syntar-agent -m 0640 "$root/deploy/agent.json.example" /etc/syntar/agent.json; fi
install -m 0644 "$root/deploy/syntar-agent.service" /etc/systemd/system/syntar-agent.service
systemctl daemon-reload
cat <<'NOTICE'
Installed, but not enrolled or started. Docker group access is root-equivalent.
Review /etc/syntar/agent.json, pin and pre-pull the approved image, and confirm
local limits. The pilot runtime requires explicit allow_unenforced_disk=true.
Then generate an enrollment code in Portal and run:
  sudo -u syntar-agent syntar connect
  sudo systemctl enable --now syntar-agent
NOTICE
