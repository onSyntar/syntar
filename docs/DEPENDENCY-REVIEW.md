# Dependency review

Reviewed November 30, 2026 against `Cargo.lock`.

- `cargo audit` loaded 1,591 RustSec advisories and reported no vulnerable dependencies across 191 resolved packages.
- `cargo metadata --locked` reported a license expression for every resolved package.
- Resolved license expressions are permissive or offer a permissive choice compatible with Apache-2.0 distribution: Apache-2.0, MIT, ISC, BSD-3-Clause, Unicode-3.0, Zlib, Unlicense, CDLA-Permissive-2.0, BSL-1.0, and Apache-2.0 with LLVM exception. One target-specific expression offers `MIT OR Apache-2.0 OR LGPL-2.1-or-later`; distribution relies on the permissive options, not LGPL.
- Dependencies are referenced through Cargo and are not copied into this repository.

This review is evidence for the current lockfile only. CI formatting/check/test/lint gates, Dependabot, and RustSec scanning must remain active. The tag release workflow generates CycloneDX SBOMs for Agent, CLI, and Protocol and packages the Apache license; each release still requires review of the generated SBOMs and any retained third-party notice obligations.
