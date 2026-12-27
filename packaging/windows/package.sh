#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:?usage: package.sh <version>}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="${ROOT}/target/x86_64-pc-windows-gnu/release/emumble.exe"
FFMPEG_DIR="${FFMPEG_DIR:-}"
ARTIFACTS="${ROOT}/dist/artifacts"
STAGE_NAME="emumble-${VERSION}-windows-x64"
STAGE="${ROOT}/dist/work/${STAGE_NAME}"
PORTABLE_ZIP="${ARTIFACTS}/${STAGE_NAME}-portable.zip"
INSTALLER="${ARTIFACTS}/${STAGE_NAME}-setup.exe"
RAW_EXE="${ARTIFACTS}/emumble-windows-x64.exe"
MINGW_WINPTHREAD_DLL_DIR="${MINGW_WINPTHREAD_DLL_DIR:-}"

resolve_mingw_dll() {
  local dll="$1"
  local candidate
  candidate="$(x86_64-w64-mingw32-gcc -print-file-name="${dll}")"
  if [[ "${candidate}" != "${dll}" && -f "${candidate}" ]]; then
    printf '%s\n' "${candidate}"
    return 0
  fi
  if [[ -n "${MINGW_WINPTHREAD_DLL_DIR}" && -f "${MINGW_WINPTHREAD_DLL_DIR}/${dll}" ]]; then
    printf '%s\n' "${MINGW_WINPTHREAD_DLL_DIR}/${dll}"
    return 0
  fi
  return 1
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
for dll in libgcc_s_seh-1.dll libstdc++-6.dll libwinpthread-1.dll; do
  if ! path="$(resolve_mingw_dll "${dll}")"; then
    echo "error: could not locate required MinGW runtime DLL ${dll}; set MINGW_WINPTHREAD_DLL_DIR to the directory containing Winpthreads DLLs" >&2
    exit 1
  fi
  cp "${path}" "${STAGE}/"
done
for dll in libmcfgthread-2.dll; do
  if path="$(resolve_mingw_dll "${dll}")"; then
    cp "${path}" "${STAGE}/"
  fi
done

install -m 0644 "${ROOT}/README.md" "${STAGE}/README.md"
install -m 0644 "${ROOT}/packaging/README.md" "${STAGE}/PACKAGING.md"
install -m 0644 "${ROOT}/LICENSE-MIT" "${STAGE}/LICENSE-MIT"
install -m 0644 "${ROOT}/LICENSE-APACHE" "${STAGE}/LICENSE-APACHE"

rm -f "${PORTABLE_ZIP}" "${INSTALLER}" "${RAW_EXE}"
(cd "${ROOT}/dist/work" && zip -qr "${PORTABLE_ZIP}" "${STAGE_NAME}")
cp "${BIN}" "${RAW_EXE}"
makensis -V2 \
  -DVERSION="${VERSION}" \
  -DSOURCE_DIR="${STAGE}" \
  -DOUTFILE="${INSTALLER}" \
  "${ROOT}/packaging/windows/installer.nsi"

for artifact in "${PORTABLE_ZIP}" "${INSTALLER}" "${RAW_EXE}"; do
  if [[ ! -s "${artifact}" ]]; then
    echo "error: expected artifact was not created: ${artifact}" >&2
    exit 1
  fi
done
ls -lh "${PORTABLE_ZIP}" "${INSTALLER}" "${RAW_EXE}"
