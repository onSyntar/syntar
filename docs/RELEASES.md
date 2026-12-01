# Release integrity

Syntar open-component releases are early Closed Beta prereleases for isolated Linux testing. A release tag must be an exact semantic version matching every workspace package. The release workflow currently builds only `x86_64-unknown-linux-gnu`.

Each release contains:

- a deterministic archive with the Agent and CLI binaries, the protocol source, deployment examples, installer, license, documentation, and SBOM copies;
- separate CycloneDX 1.6 JSON SBOMs for Agent, CLI, and Protocol;
- `SHA256SUMS` covering the archive and every standalone SBOM.

The tag-triggered GitHub workflow creates a Sigstore-backed GitHub artifact attestation for every file named by `SHA256SUMS`. It creates the GitHub release as a draft, uploads all assets, and only then publishes it as a prerelease. Publishing a tag is a maintainer release approval; pull requests and ordinary branch pushes cannot publish releases.

## Verify a downloaded release

Download all assets for one release into an empty directory, then verify the checksums:

```sh
sha256sum -c SHA256SUMS
```

Verify the provenance of any downloaded asset with GitHub CLI:

```sh
gh attestation verify syntar-0.1.0-x86_64-unknown-linux-gnu.tar.gz \
  --repo onSyntar/syntar
```

Verification must identify `onSyntar/syntar` and the release workflow before the artifact is trusted. Checksums detect corruption but are not an authenticity proof by themselves.

After verification and review, the extracted bundle's installer locates its packaged `bin/` directory automatically:

```sh
sudo scripts/install-agent-local.sh
```

The installer does not enroll or start the Agent.

## Local packaging check

Install the exact SBOM generator used by CI, provide an empty output directory, and run the packaging script with a version matching the workspace:

```sh
cargo install cargo-cyclonedx --version 0.5.10 --locked
SYNTAR_RELEASE_DIR=/tmp/syntar-release \
  scripts/package-release.sh v0.1.0 x86_64-unknown-linux-gnu
```

No release is created until an authorized maintainer pushes a matching version tag.
