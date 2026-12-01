#!/usr/bin/env bash
# Build a deterministic, checksummed Linux release bundle and CycloneDX SBOMs.
set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo "usage: $0 vMAJOR.MINOR.PATCH TARGET" >&2
  exit 64
fi

tag=$1
target=$2
if [[ ! $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "release tag must be a semantic version beginning with v" >&2
  exit 64
fi
if [[ $target != x86_64-unknown-linux-gnu ]]; then
  echo "unsupported release target: $target" >&2
  exit 64
fi

version=${tag#v}
release_dir=${SYNTAR_RELEASE_DIR:-dist}
if [[ -z $release_dir || $release_dir == / || $release_dir == . ]]; then
  echo "refusing unsafe release directory: $release_dir" >&2
  exit 64
fi
mkdir -p "$release_dir"
if [[ -n $(find "$release_dir" -mindepth 1 -maxdepth 1 -print -quit) ]]; then
  echo "release directory must be empty: $release_dir" >&2
  exit 64
fi

manifest_version=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c '
import json, sys
packages = json.load(sys.stdin)["packages"]
versions = {p["version"] for p in packages if p["name"] in {"syntar", "syntar-agent", "syntar-protocol"}}
if len(versions) != 1:
    raise SystemExit("release packages do not share exactly one version")
print(versions.pop())
')
if [[ $manifest_version != "$version" ]]; then
  echo "tag version $version does not match workspace version $manifest_version" >&2
  exit 65
fi

source_date_epoch=${SOURCE_DATE_EPOCH:-$(git show -s --format=%ct HEAD)}
if [[ ! $source_date_epoch =~ ^[0-9]+$ ]]; then
  echo "SOURCE_DATE_EPOCH must be an integer" >&2
  exit 65
fi
export SOURCE_DATE_EPOCH=$source_date_epoch

agent_bom=crates/agent/syntar-release.json
cli_bom=crates/cli/syntar-release.json
protocol_bom=crates/protocol/syntar-release.json
for generated in "$agent_bom" "$cli_bom" "$protocol_bom"; do
  if [[ -e $generated ]]; then
    echo "refusing to overwrite existing file: $generated" >&2
    exit 73
  fi
done

stage_root=$(mktemp -d)
cleanup() {
  rm -f "$agent_bom" "$cli_bom" "$protocol_bom"
  rm -rf "$stage_root"
}
trap cleanup EXIT

cargo build --release --locked --target "$target" -p syntar-agent -p syntar
cargo cyclonedx \
  --format json \
  --spec-version 1.6 \
  --target "$target" \
  --override-filename syntar-release

for generated in "$agent_bom" "$cli_bom" "$protocol_bom"; do
  python3 -m json.tool "$generated" >/dev/null
done

bundle_name="syntar-${version}-${target}"
bundle_root="$stage_root/$bundle_name"
install -d \
  "$bundle_root/bin" \
  "$bundle_root/deploy" \
  "$bundle_root/docs" \
  "$bundle_root/protocol/src" \
  "$bundle_root/sbom" \
  "$bundle_root/scripts"
install -m 0755 "target/$target/release/syntar-agent" "$bundle_root/bin/syntar-agent"
install -m 0755 "target/$target/release/syntar" "$bundle_root/bin/syntar"
install -m 0755 scripts/install-agent-local.sh "$bundle_root/scripts/install-agent-local.sh"
install -m 0644 deploy/agent.json.example "$bundle_root/deploy/agent.json.example"
install -m 0644 deploy/syntar-agent.service "$bundle_root/deploy/syntar-agent.service"
install -m 0644 crates/protocol/Cargo.toml "$bundle_root/protocol/Cargo.toml"
install -m 0644 crates/protocol/src/lib.rs "$bundle_root/protocol/src/lib.rs"
install -m 0644 docs/PROTOCOL.md "$bundle_root/docs/PROTOCOL.md"
install -m 0644 LICENSE "$bundle_root/LICENSE"
install -m 0644 README.md "$bundle_root/README.md"

agent_sbom="syntar-agent-${version}-${target}.cdx.json"
cli_sbom="syntar-cli-${version}-${target}.cdx.json"
protocol_sbom="syntar-protocol-${version}-${target}.cdx.json"
install -m 0644 "$agent_bom" "$release_dir/$agent_sbom"
install -m 0644 "$cli_bom" "$release_dir/$cli_sbom"
install -m 0644 "$protocol_bom" "$release_dir/$protocol_sbom"
install -m 0644 "$agent_bom" "$bundle_root/sbom/$agent_sbom"
install -m 0644 "$cli_bom" "$bundle_root/sbom/$cli_sbom"
install -m 0644 "$protocol_bom" "$bundle_root/sbom/$protocol_sbom"

archive="$release_dir/$bundle_name.tar.gz"
(
  cd "$stage_root"
  tar \
    --sort=name \
    --format=posix \
    --pax-option=delete=atime,delete=ctime \
    --mtime="@$source_date_epoch" \
    --owner=0 \
    --group=0 \
    --numeric-owner \
    -cf - \
    "$bundle_name"
) | gzip -n -9 >"$archive"

(
  cd "$release_dir"
  sha256sum "$bundle_name.tar.gz" "$agent_sbom" "$cli_sbom" "$protocol_sbom" \
    | LC_ALL=C sort -k2 >SHA256SUMS
)

echo "Created release assets in $release_dir"
