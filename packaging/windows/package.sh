#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:?usage: package.sh <version>}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="${EMUMBLE_BIN:-${ROOT}/target/release/emumble.exe}"
FFMPEG_DIR="${FFMPEG_DIR:-}"
ARTIFACTS="${ROOT}/dist/artifacts"
STAGE_NAME="emumble-${VERSION}-windows-x64"
STAGE="${ROOT}/dist/work/${STAGE_NAME}"
PORTABLE_ZIP="${ARTIFACTS}/${STAGE_NAME}-portable.zip"
INSTALLER="${ARTIFACTS}/${STAGE_NAME}-setup.exe"
RAW_EXE="${ARTIFACTS}/emumble-windows-x64.exe"

if [[ -n "${FFMPEG_DIR}" ]] && command -v cygpath >/dev/null 2>&1; then
  FFMPEG_DIR="$(cygpath -u "${FFMPEG_DIR}")"
fi

to_native_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -w "$1"
  else
    printf '%s\n' "$1"
  fi
}

if [[ ! -f "${BIN}" ]]; then
  echo "error: missing Windows release binary at ${BIN}" >&2
  exit 1
fi
if [[ -z "${FFMPEG_DIR}" || ! -d "${FFMPEG_DIR}/bin" ]]; then
  echo "error: FFMPEG_DIR must point at an extracted Windows FFmpeg SDK" >&2
  exit 1
fi
if ! command -v makensis >/dev/null 2>&1; then
  echo "error: makensis (NSIS) is required to build the Windows installer" >&2
  exit 1
fi

rm -rf "${STAGE}"
mkdir -p "${STAGE}" "${ARTIFACTS}"

cp "${BIN}" "${STAGE}/emumble.exe"
find "${FFMPEG_DIR}/bin" -maxdepth 1 -type f -iname '*.dll' -exec cp -t "${STAGE}" {} +

cp "${ROOT}/README.md" "${STAGE}/README.md"
cp "${ROOT}/packaging/README.md" "${STAGE}/PACKAGING.md"
cp "${ROOT}/LICENSE-MIT" "${STAGE}/LICENSE-MIT"
cp "${ROOT}/LICENSE-APACHE" "${STAGE}/LICENSE-APACHE"

rm -f "${PORTABLE_ZIP}" "${INSTALLER}" "${RAW_EXE}"
if command -v zip >/dev/null 2>&1; then
  (cd "${ROOT}/dist/work" && zip -qr "${PORTABLE_ZIP}" "${STAGE_NAME}")
elif command -v 7z >/dev/null 2>&1; then
  (cd "${ROOT}/dist/work" && 7z a -tzip "$(to_native_path "${PORTABLE_ZIP}")" "${STAGE_NAME}" >/dev/null)
else
  echo "error: zip or 7z is required to build the portable archive" >&2
  exit 1
fi
cp "${BIN}" "${RAW_EXE}"
makensis -V2 \
  -DVERSION="${VERSION}" \
  -DSOURCE_DIR="$(to_native_path "${STAGE}")" \
  -DOUTFILE="$(to_native_path "${INSTALLER}")" \
  "$(to_native_path "${ROOT}/packaging/windows/installer.nsi")"

for artifact in "${PORTABLE_ZIP}" "${INSTALLER}" "${RAW_EXE}"; do
  if [[ ! -s "${artifact}" ]]; then
    echo "error: expected artifact was not created: ${artifact}" >&2
    exit 1
  fi
done
ls -lh "${PORTABLE_ZIP}" "${INSTALLER}" "${RAW_EXE}"
