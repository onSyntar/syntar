# Agent protocol v1

The shared Rust crate defines the serialized Agent/Core contract. JSON uses the Rust field names shown by the public types.

## Enrollment and authentication

The Agent posts a single-use enrollment code and inventory to `/api/agent/enroll`. A successful response returns a node UUID and bearer credential. The credential is stored mode 0600 inside the mode 0700 state directory and is used only for Agent endpoints.

## Heartbeat and jobs

- `POST /api/agent/heartbeat` sends inventory and bounded host telemetry.
- `POST /api/agent/claim` returns at most one leased job.
- `POST /api/agent/complete` submits the job ID, lease ID, success flag, bounded output, and observed state.

Job actions are a tagged enum: create, start, stop, restart, delete, logs, console, read properties, and write properties. There is no arbitrary shell action. Console and restart actions are explicitly non-retry-safe; destructive deletion is idempotent and retry-safe at the protocol layer.

## Resource and network bounds

Capacity is expressed as MiB of RAM, hardware/software thread count, and MiB of disk. Game capacity validates explicit minimums and maximums. Published game ports are restricted to 30000–39999. Console input is nonempty, at most 512 bytes, and rejects control characters. Captured log output is bounded to 32 KiB.

`PROTOCOL_VERSION` is currently `1`. Incompatible wire changes require a new version and a documented compatibility plan.

