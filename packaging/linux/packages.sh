#!/usr/bin/env bash
# Build the .deb and .rpm packages from a Linux release binary.
#
#   packaging/linux/packages.sh <tag> <target triple> <rustyard binary> <out dir>
#
# Writes rustyard_<version>-1_<arch>.deb and rustyard-<version>-1.<arch>.rpm,
# each with a .sha256 file, to <out dir>. Uses nfpm from PATH, or downloads
# the version pinned below and checks it.
set -euo pipefail

NFPM_VERSION=2.49.2
NFPM_SHA256_x86_64=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15
NFPM_SHA256_arm64=c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde

tag=${1:?release tag, for example v0.3.6}
target=${2:?target triple, for example x86_64-unknown-linux-gnu}
binary=${3:?the rustyard program built for that target}
out=${4:?output directory}
mkdir -p "$out"
out=$(cd "$out" && pwd)

root=$(cd "$(dirname "$0")/../.." && pwd)
version=${tag#v}

# nfpm takes Debian's name for the architecture and uses the rpm name
# (x86_64, aarch64) by itself.
case "$target" in
  x86_64-unknown-linux-gnu) deb_arch=amd64 rpm_arch=x86_64 ;;
  aarch64-unknown-linux-gnu) deb_arch=arm64 rpm_arch=aarch64 ;;
  *) echo "no Linux packages for $target" >&2; exit 1 ;;
esac

stage=$root/target/nfpm
mkdir -p "$stage"
install -m 755 "$binary" "$stage/rustyard"

nfpm=$(command -v nfpm || true)
if [ -z "$nfpm" ]; then
  case "$(uname -sm)" in
    "Linux x86_64") nfpm_arch=x86_64 sum=$NFPM_SHA256_x86_64 ;;
    "Linux aarch64") nfpm_arch=arm64 sum=$NFPM_SHA256_arm64 ;;
    *) echo "install nfpm $NFPM_VERSION (https://nfpm.goreleaser.com) and run again" >&2; exit 1 ;;
  esac
  tarball=$stage/nfpm_${NFPM_VERSION}_Linux_${nfpm_arch}.tar.gz
  curl -fsSLo "$tarball" "https://github.com/goreleaser/nfpm/releases/download/v$NFPM_VERSION/${tarball##*/}"
  echo "$sum  $tarball" | sha256sum -c --quiet -
  tar -xzf "$tarball" -C "$stage" nfpm
  nfpm=$stage/nfpm
fi

# Debian packages carry a changelog; this one points to the release notes.
# The version carries the package revision (-1), as the package does.
cat > "$stage/changelog.yml" <<YAML
- semver: $version-1
  date: $(date -u +%Y-%m-%dT%H:%M:%SZ)
  packager: Mikkel Skretteberg <mikkel@mskre.no>
  deb:
    urgency: medium
    distributions:
      - stable
  changes:
    - note: Release notes at https://github.com/rustyardorg/rustyard/releases/tag/$tag
YAML

cd "$root"
for packager in deb rpm; do
  RUSTYARD_VERSION=$version RUSTYARD_ARCH=$deb_arch \
    "$nfpm" package --config packaging/nfpm.yaml --packager "$packager" --target "$out/"
done

cd "$out"
for f in "rustyard_${version}-1_${deb_arch}.deb" "rustyard-${version}-1.${rpm_arch}.rpm"; do
  [ -f "$f" ] || { echo "nfpm did not write $f" >&2; exit 1; }
  sha256sum "$f" > "$f.sha256"
done
