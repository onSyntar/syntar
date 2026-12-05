# Agent protocol v1

The shared Rust crate defines the serialized Agent/Core contract. JSON uses the Rust field names shown by the public types.

## Enrollment and authentication

The Agent posts a single-use enrollment code and inventory to `/api/agent/enroll`. A successful response returns a node UUID and bearer credential. The credential is stored mode 0600 inside the mode 0700 state directory and is used only for Agent endpoints.

Before accepting work at startup and every 24 hours, the Agent writes a new random secret to `pending-credential-rotation.json`, fsyncs it, then posts it to `/api/agent/credentials/rotate`. Core stores only its hash and returns the bounded lifetime. On a lost response, the pending secret first authenticates an idempotent retry; the prior secret can finish only that exact replacement during Core's short recovery overlap. It is not valid for heartbeat, claim, completion, or a different replacement. The Agent atomically replaces `credentials.json` only after success.

## Heartbeat and jobs

- `POST /api/agent/heartbeat` sends inventory and bounded host telemetry.
- `POST /api/agent/claim` returns at most one leased job.
- `POST /api/agent/renew` extends only the exact current job/lease pair while work continues. The Agent requests renewal every five minutes; Core owns the extension length and maximum renewable age.
- `POST /api/agent/complete` submits the job ID, lease ID, success flag, bounded output, and observed state.

Job actions are a tagged enum: create, start, stop, restart, delete, logs, console, read properties, and write properties. There is no arbitrary shell action. Console and restart actions are explicitly non-retry-safe; destructive deletion is idempotent and retry-safe at the protocol layer.

## Resource and network bounds

Capacity is expressed as MiB of RAM, hardware/software thread count, and MiB of disk. Game capacity validates explicit minimums and maximums. Published game ports are restricted to 30000–39999. Console input is nonempty, at most 512 bytes, and rejects control characters. Captured log output is bounded to 32 KiB.

`PROTOCOL_VERSION` is currently `1`. Incompatible wire changes require a new version and a documented compatibility plan.
