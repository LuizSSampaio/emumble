#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TOOLS_DIR="${ROOT}/dist/tools"
mkdir -p "${TOOLS_DIR}"

NFPM_URL="https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Linux_x86_64.tar.gz"
NFPM_SHA256="494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15"
LINUXDEPLOY_URL="https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage"
LINUXDEPLOY_SHA256="c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d"
APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"

fetch_tool() {
  local name="$1" url="$2" sha256="$3" target="$4"
  if [[ -x "${target}" ]]; then
    return
  fi
  local tmp
  tmp="$(mktemp)"
  curl -fsSL --retry 3 --retry-delay 2 --retry-connrefused -o "${tmp}" "${url}"
  echo "${sha256}  ${tmp}" | sha256sum -c -
  install -m 0755 "${tmp}" "${target}"
  rm -f "${tmp}"
  echo "installed ${name} -> ${target}"
}

fetch_tool linuxdeploy "${LINUXDEPLOY_URL}" "${LINUXDEPLOY_SHA256}" "${TOOLS_DIR}/linuxdeploy"
fetch_tool appimagetool "${APPIMAGETOOL_URL}" "${APPIMAGETOOL_SHA256}" "${TOOLS_DIR}/appimagetool"

if [[ ! -x "${TOOLS_DIR}/nfpm" ]]; then
  tmp_dir="$(mktemp -d)"
  trap 'rm -rf "${tmp_dir}"' EXIT
  archive="${tmp_dir}/nfpm.tar.gz"
  curl -fsSL --retry 3 --retry-delay 2 --retry-connrefused -o "${archive}" "${NFPM_URL}"
  echo "${NFPM_SHA256}  ${archive}" | sha256sum -c -
  tar -xzf "${archive}" -C "${tmp_dir}" nfpm
  install -m 0755 "${tmp_dir}/nfpm" "${TOOLS_DIR}/nfpm"
  echo "installed nfpm -> ${TOOLS_DIR}/nfpm"
fi
