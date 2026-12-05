# Syntar open components

**Synchronized Stars.** This repository contains the open-source edge and developer-facing components of Syntar:

- `syntar-agent`: the Linux service that connects a customer-owned machine to Syntar.
- `syntar`: the command-line client foundation.
- `syntar-protocol`: the versioned Agent/Core data contract and resource types.

Syntar Core, Portal, billing, placement, orchestration, capacity management, centralized networking, and staff operations are maintained separately as proprietary software. The public components do not require proprietary source to build or test; they communicate through a documented HTTPS protocol.

## Status

This is an early, unvalidated Closed Beta candidate—not a production Agent. It currently supports a deliberately narrow, single-tenant Linux pilot for one reviewed Minecraft runtime. Do not install it on a host containing sensitive data or other customers.

The Agent uses Docker through the local Docker socket. Docker-group access is root-equivalent. The current pilot does not enforce disk quotas and therefore advertises no game runtimes unless the operator explicitly sets `allow_unenforced_disk=true` on an isolated test host.

## Build and test

Install stable Rust with Rust 2024 support (minimum 1.85), then run:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo test --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

The repository contains no production credentials, private infrastructure inventory, customer data, or proprietary control-plane source.

## Agent configuration

Review `deploy/agent.json.example`. Replace the image placeholder with a locally reviewed immutable `itzg/minecraft-server@sha256:...` digest. The Agent rejects tags and malformed digests. Confirm the state directory, Docker data filesystem, bind address, and local resource limits before enrollment.

Build release binaries with:

```sh
cargo build --release --locked -p syntar-agent -p syntar
```

Tagged releases add deterministic Linux archives, SHA-256 checksums, CycloneDX SBOMs, and Sigstore-backed GitHub artifact attestations. Verify release provenance before installing a downloaded binary; see [docs/RELEASES.md](docs/RELEASES.md). No release is published by an ordinary branch push.

After reviewing the installer, an operator may install locally with `sudo scripts/install-agent-local.sh`. The script installs binaries and a hardened systemd unit but does not enroll or start the Agent.

## Security model

- Outbound HTTPS only, except explicit loopback development mode.
- Single-use enrollment code followed by a private, node-scoped bearer credential that automatically rotates every 24 hours against a 30-day server expiry.
- Versioned, typed jobs; no general-purpose shell job or tenant-supplied image.
- Immutable runtime image digest and fixed container construction.
- Bounded console commands, output, port range, and resource inputs.
- Durable local pending-result journal and exclusive process lock.
- Crash-safe mode-0600 credential replacement state; a lost rotation response can be completed idempotently without authorizing the old token for ordinary Agent work.
- Five-minute exact-lease renewal during active work; the control plane applies the bounded lease duration and maximum job age.

Important remaining gates include stronger node identity such as mTLS, signed updates, privilege separation, full reconciliation, enforced disk quotas, validated world backup/restore, and an independent security review. See [SECURITY.md](SECURITY.md).

## License

Original Syntar code in this repository is licensed under Apache License 2.0. Syntar names and logos are trademarks and are not licensed for confusing or misleading use. Dependencies remain under their respective licenses.
