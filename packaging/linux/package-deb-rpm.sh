#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:?usage: package-deb-rpm.sh <version>}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TOOLS="${ROOT}/dist/tools"
NFPM="${TOOLS}/nfpm"

if [[ ! -x "${NFPM}" ]]; then
  echo "error: missing nfpm at ${NFPM}; run install-packaging-tools.sh" >&2
  exit 1
fi
if [[ ! -x "${ROOT}/dist/emumble" ]]; then
  echo "error: missing Linux release binary at ${ROOT}/dist/emumble" >&2
  exit 1
fi

export PKG_VERSION="${VERSION}"
export PKG_ARCH="amd64"
mkdir -p "${ROOT}/dist/artifacts"
cd "${ROOT}"

"${NFPM}" package \
  --config "${ROOT}/packaging/linux/nfpm.yaml" \
  --packager deb \
  --target "${ROOT}/dist/artifacts/emumble_${VERSION}_amd64.deb"

"${NFPM}" package \
  --config "${ROOT}/packaging/linux/nfpm.yaml" \
  --packager rpm \
  --target "${ROOT}/dist/artifacts/emumble-${VERSION}-1.x86_64.rpm"

ls -lh \
  "${ROOT}/dist/artifacts/emumble_${VERSION}_amd64.deb" \
  "${ROOT}/dist/artifacts/emumble-${VERSION}-1.x86_64.rpm"
