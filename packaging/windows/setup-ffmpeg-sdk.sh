#!/usr/bin/env bash
set -euo pipefail

: "${FFMPEG_URL:?FFMPEG_URL is required}"
: "${FFMPEG_CACHE_DIR:?FFMPEG_CACHE_DIR is required}"
FFMPEG_CACHE_HIT="${FFMPEG_CACHE_HIT:-false}"

if [[ "${FFMPEG_CACHE_HIT}" != "true" ]]; then
  archive="$(mktemp --suffix=.zip)"
  trap 'rm -f "${archive}"' EXIT
  curl -fsSL --retry 3 --retry-delay 2 --retry-connrefused -o "${archive}" "${FFMPEG_URL}"
  rm -rf "${FFMPEG_CACHE_DIR}"
  mkdir -p "${FFMPEG_CACHE_DIR}"
  unzip -q "${archive}" -d "${FFMPEG_CACHE_DIR}"
fi

ffmpeg_dir="$(find "${FFMPEG_CACHE_DIR}" -mindepth 1 -maxdepth 2 -type d -exec test -d '{}/include/libavutil' -a -d '{}/lib' ';' -print -quit)"
if [[ -z "${ffmpeg_dir}" ]]; then
  echo "error: could not locate FFmpeg include/libavutil and lib/ under ${FFMPEG_CACHE_DIR}" >&2
  exit 1
fi

echo "FFMPEG_DIR=${ffmpeg_dir}" >> "${GITHUB_ENV}"
echo "PKG_CONFIG_PATH_x86_64_pc_windows_gnu=${ffmpeg_dir}/lib/pkgconfig" >> "${GITHUB_ENV}"

clang_args="--target=x86_64-w64-mingw32 -D__AMXINTRIN_H -D__AMX_FP16INTRIN_H -D__AMX_COMPLEXINTRIN_H -D__AMXFP8INTRIN_H -D__AMX_AVX512INTRIN_H -D__AMXMOVRSINTRIN_H -D__AMX_BF16TRANSPOSEINTRIN_H -D__AMX_COMPLEXTRANSPOSEINTRIN_H -D__AMX_FP16TRANSPOSEINTRIN_H -D__AMX_MOVRS_TRANSPOSEINTRIN_H -D__AMX_TF32INTRIN_H -D__AMX_TF32TRANSPOSEINTRIN_H -D__AMX_TRANSPOSEINTRIN_H"
while IFS= read -r inc_dir; do
  inc_dir="${inc_dir% (framework directory)}"
  [[ -d "${inc_dir}" ]] && clang_args="${clang_args} -idirafter${inc_dir}"
done < <(x86_64-w64-mingw32-gcc -E -Wp,-v -xc /dev/null 2>&1 | sed -n '/#include <...> search starts here:/,/End of search list./p' | sed '1d;$d' | sed 's/^ *//')

shim_dir="${RUNNER_TEMP}/mingw-shims"
mkdir -p "${shim_dir}"
: > "${shim_dir}/d3d12video.h"
clang_args="${clang_args} -idirafter${shim_dir}"
echo "BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu=${clang_args}" >> "${GITHUB_ENV}"
