#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:?usage: package-appimage.sh <version>}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TOOLS="${ROOT}/dist/tools"
BIN="${ROOT}/dist/emumble"
DESKTOP="${ROOT}/packaging/linux/emumble.desktop"
ICON="${ROOT}/packaging/linux/emumble.svg"
WORK="${ROOT}/dist/work/appimage"
APPDIR="${WORK}/emumble.AppDir"
OUT="${ROOT}/dist/artifacts/emumble-${VERSION}-linux-x64.AppImage"

if [[ ! -x "${BIN}" ]]; then
  echo "error: missing Linux release binary at ${BIN}" >&2
  exit 1
fi
for tool in linuxdeploy appimagetool; do
  if [[ ! -x "${TOOLS}/${tool}" ]]; then
    echo "error: missing packaging tool ${TOOLS}/${tool}; run install-packaging-tools.sh" >&2
    exit 1
  fi
done

rm -rf "${WORK}"
mkdir -p "${APPDIR}" "${ROOT}/dist/artifacts"

export APPIMAGE_EXTRACT_AND_RUN=1
export ARCH=x86_64
"${TOOLS}/linuxdeploy" \
  --appdir "${APPDIR}" \
  --executable "${BIN}" \
  --desktop-file "${DESKTOP}" \
  --icon-file "${ICON}"

install -Dm644 "${ROOT}/packaging/README.md" "${APPDIR}/usr/share/doc/emumble/PACKAGING.md"
install -Dm644 "${ROOT}/LICENSE-MIT" "${APPDIR}/usr/share/doc/emumble/LICENSE-MIT"
install -Dm644 "${ROOT}/LICENSE-APACHE" "${APPDIR}/usr/share/doc/emumble/LICENSE-APACHE"

"${TOOLS}/appimagetool" --no-appstream "${APPDIR}" "${OUT}"
chmod +x "${OUT}"
ls -lh "${OUT}"
