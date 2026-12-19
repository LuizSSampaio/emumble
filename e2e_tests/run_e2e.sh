#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -n "${EMUMBLE_REPO_ROOT:-}" ]]; then
  REPO_ROOT="$(cd -- "$EMUMBLE_REPO_ROOT" && pwd)"
  REPO_ROOT_OVERRIDDEN=1
else
  REPO_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"
  REPO_ROOT_OVERRIDDEN=0
fi

STRICT_ENV="${E2E_STRICT_ENV:-0}"
CARGO_HOME_EFF="${CARGO_HOME:-${HOME:+${HOME}/.cargo}}"
if [[ -n "$CARGO_HOME_EFF" ]]; then
  export CARGO_HOME="$CARGO_HOME_EFF"
fi

STRUCTURAL_ONLY=0
SHOW_LIST=0
RUN_ALL=0
declare -a SELECTED_TIERS=()

usage() {
  cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Run the standalone opaque-box Phase 1 E2E suite for emumble.

Options:
  --tier <1|2|3|4>      Run structural + Rust E2E checks for a specific tier (repeatable)
  --tier=<1|2|3|4>      Same as --tier <N>
  --all                 Run all tiers (1, 2, 3, 4) sequentially (default if no tier given)
  --structural-only     Run only Python/Cargo structural, toolchain, CI, and smoke checks
  --list                List all registered check IDs and exit 0
  -h, --help            Print this usage message and exit 0

Environment variables:
  EMUMBLE_REPO_ROOT     Override target repository root (default: parent of e2e_tests/)
  E2E_STRICT_ENV=1      Promote [SKIP] environment checks to [FAIL]
  CARGO_HOME            Cargo home directory (effective: ${CARGO_HOME_EFF:-<unset>})
EOF
}

validate_tier() {
  local t="$1"
  case "$t" in
    1|2|3|4) ;;
    *)
      echo "Error: invalid tier '$t' (expected 1, 2, 3, or 4)" >&2
      exit 2
      ;;
  esac
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tier)
      if [[ $# -lt 2 ]]; then
        echo "Error: --tier requires an argument (1..4)" >&2
        exit 2
      fi
      validate_tier "$2"
      SELECTED_TIERS+=("$2")
      shift 2
      ;;
    --tier=*)
      val="${1#--tier=}"
      validate_tier "$val"
      SELECTED_TIERS+=("$val")
      shift
      ;;
    --all)
      RUN_ALL=1
      shift
      ;;
    --structural-only)
      STRUCTURAL_ONLY=1
      shift
      ;;
    --list)
      SHOW_LIST=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Error: unknown argument '$1'" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ "$SHOW_LIST" -eq 1 ]]; then
  echo "=== Registered Structural Checks (49) ==="
  PYTHONPATH="$SCRIPT_DIR" python3 -B "$SCRIPT_DIR/checks/__init__.py" --list
  echo "=== Rust E2E Tier Filters (cargo test --manifest-path e2e_tests/Cargo.toml) ==="
  echo "T1: e2e_t1_"
  echo "T2: e2e_t2_"
  echo "T3: e2e_t3_"
  echo "T4: e2e_t4_"
  echo "=== Conditional Environment Probes ==="
  echo "ENV-MINGW: x86_64-pc-windows-gnu + x86_64-w64-mingw32-gcc + nasm"
  echo "ENV-NIX: nix-instantiate / devenv"
  echo "ENV-SHELLCHECK: shellcheck"
  echo "ENV-YAMLLINT: yamllint"
  exit 0
fi

if [[ "$RUN_ALL" -eq 1 || ${#SELECTED_TIERS[@]} -eq 0 ]]; then
  SELECTED_TIERS=(1 2 3 4)
else
  declare -a DEDUP_TIERS=()
  for t in "${SELECTED_TIERS[@]}"; do
    seen=0
    for dt in "${DEDUP_TIERS[@]+"${DEDUP_TIERS[@]}"}"; do
      if [[ "$dt" == "$t" ]]; then
        seen=1
        break
      fi
    done
    if [[ "$seen" -eq 0 ]]; then
      DEDUP_TIERS+=("$t")
    fi
  done
  SELECTED_TIERS=("${DEDUP_TIERS[@]}")
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

PASS_COUNT=0
FAIL_COUNT=0
SKIP_COUNT=0

record_skip_or_fail() {
  local id="$1"
  local msg="$2"
  if [[ "$STRICT_ENV" == "1" ]]; then
    echo "[FAIL] ${id}: [strict-env] ${msg}"
    FAIL_COUNT=$((FAIL_COUNT + 1))
  else
    echo "[SKIP] ${id}: ${msg}"
    SKIP_COUNT=$((SKIP_COUNT + 1))
  fi
}

if [[ "$REPO_ROOT_OVERRIDDEN" -eq 1 ]]; then
  E2E_MANIFEST="$REPO_ROOT/e2e_tests/Cargo.toml"
else
  E2E_MANIFEST="$SCRIPT_DIR/Cargo.toml"
fi

RUN_ENV_PROBES=0
for t in "${SELECTED_TIERS[@]}"; do
  if [[ "$t" == "2" || "$t" == "4" ]]; then
    RUN_ENV_PROBES=1
    break
  fi
done
if [[ "$RUN_ALL" -eq 1 || ${#SELECTED_TIERS[@]} -eq 4 ]]; then
  RUN_ENV_PROBES=1
fi

for t in "${SELECTED_TIERS[@]}"; do
  echo "=== Tier ${t}: Python Structural Checks ==="
  TIER_JSON="$TMP_DIR/tier_${t}.json"
  PY_ARGS=(
    --tier "$t"
    --repo-root "$REPO_ROOT"
    --json-out "$TIER_JSON"
  )
  if [[ "$STRUCTURAL_ONLY" -eq 1 ]]; then
    PY_ARGS+=(--structural-only)
  fi
  if [[ "$STRICT_ENV" == "1" ]]; then
    PY_ARGS+=(--strict-env)
  fi

  py_rc=0
  PYTHONPATH="$SCRIPT_DIR" python3 -B "$SCRIPT_DIR/checks/__init__.py" "${PY_ARGS[@]}" || py_rc=$?

  if [[ -f "$TIER_JSON" ]]; then
    read -r t_pass t_fail t_skip < <(
      python3 -B - "$TIER_JSON" <<'PYEOF'
import json, sys
with open(sys.argv[1], "r", encoding="utf-8") as fh:
    d = json.load(fh)
print(int(d.get("pass", 0)), int(d.get("fail", 0)), int(d.get("skip", 0)))
PYEOF
    )
    PASS_COUNT=$((PASS_COUNT + t_pass))
    FAIL_COUNT=$((FAIL_COUNT + t_fail))
    SKIP_COUNT=$((SKIP_COUNT + t_skip))
  else
    echo "[FAIL] CHECKS-T${t}: Python structural runner exited ${py_rc} without producing JSON summary"
    FAIL_COUNT=$((FAIL_COUNT + 1))
  fi

  if [[ "$STRUCTURAL_ONLY" -eq 0 ]]; then
    echo "=== Tier ${t}: Rust Opaque-Box E2E Tests (e2e_t${t}_) ==="
    if [[ ! -f "$E2E_MANIFEST" ]]; then
      echo "[FAIL] RUST-E2E-T${t}: missing $E2E_MANIFEST (cannot execute e2e_t${t}_* integration tests)"
      FAIL_COUNT=$((FAIL_COUNT + 1))
    else
      CARGO_OUT="$TMP_DIR/cargo_e2e_t${t}.log"
      cargo_rc=0
      cargo test --manifest-path "$E2E_MANIFEST" -- "e2e_t${t}_" >"$CARGO_OUT" 2>&1 || cargo_rc=$?
      cat "$CARGO_OUT"
      if [[ "$cargo_rc" -ne 0 ]]; then
        echo "[FAIL] RUST-E2E-T${t}: cargo test failed with exit code ${cargo_rc}"
        FAIL_COUNT=$((FAIL_COUNT + 1))
      else
        passed_rust=$(
          python3 -B - "$CARGO_OUT" <<'PYEOF'
import re, sys
txt = open(sys.argv[1], "r", encoding="utf-8", errors="replace").read()
total = sum(int(m.group(1)) for m in re.finditer(r"^test result:\s*ok\.\s*(\d+)\s+passed;", txt, re.MULTILINE))
print(total)
PYEOF
        )
        if [[ "$passed_rust" -gt 0 ]]; then
          echo "[PASS] RUST-E2E-T${t}: ${passed_rust} Rust E2E test(s) passed for filter e2e_t${t}_"
          PASS_COUNT=$((PASS_COUNT + 1))
        else
          echo "[FAIL] RUST-E2E-T${t}: cargo test exited 0 but 0 Rust tests passed for filter e2e_t${t}_"
          FAIL_COUNT=$((FAIL_COUNT + 1))
        fi
      fi
    fi
  fi
done

if [[ "$RUN_ENV_PROBES" -eq 1 ]]; then
  echo "=== Environment-Conditional Toolchain & Linter Probes ==="

  # ENV-MINGW
  missing_mingw=()
  has_win_target=0
  if command -v rustup >/dev/null 2>&1; then
    if rustup target list --installed 2>/dev/null | grep -qx "x86_64-pc-windows-gnu"; then
      has_win_target=1
    fi
  fi
  if [[ "$has_win_target" -eq 0 ]]; then
    missing_mingw+=("rustup target x86_64-pc-windows-gnu")
  fi
  if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    missing_mingw+=("x86_64-w64-mingw32-gcc")
  fi
  if ! command -v x86_64-w64-mingw32-ar >/dev/null 2>&1; then
    missing_mingw+=("x86_64-w64-mingw32-ar")
  fi
  prebuilt_nasm_val="${AWS_LC_SYS_PREBUILT_NASM:-}"
  prebuilt_nasm_val="${prebuilt_nasm_val#"${prebuilt_nasm_val%%[![:space:]]*}"}"
  prebuilt_nasm_val="${prebuilt_nasm_val%"${prebuilt_nasm_val##*[![:space:]]}"}"
  prebuilt_nasm_lc="${prebuilt_nasm_val,,}"
  case "$prebuilt_nasm_lc" in
    1|true|yes) has_prebuilt_nasm=1 ;;
    *) has_prebuilt_nasm=0 ;;
  esac
  if ! command -v nasm >/dev/null 2>&1 && [[ "$has_prebuilt_nasm" -eq 0 ]]; then
    missing_mingw+=("nasm")
  fi

  if [[ ${#missing_mingw[@]} -eq 0 ]]; then
    mingw_out="$TMP_DIR/mingw.log"
    mingw_rc=0
    cargo check --manifest-path "$REPO_ROOT/Cargo.toml" --workspace --target x86_64-pc-windows-gnu >"$mingw_out" 2>&1 || mingw_rc=$?
    if [[ "$mingw_rc" -eq 0 ]]; then
      echo "[PASS] ENV-MINGW: cargo check --workspace --target x86_64-pc-windows-gnu succeeded"
      PASS_COUNT=$((PASS_COUNT + 1))
    else
      cat "$mingw_out"
      echo "[FAIL] ENV-MINGW: cargo check --workspace --target x86_64-pc-windows-gnu failed (rc=${mingw_rc})"
      FAIL_COUNT=$((FAIL_COUNT + 1))
    fi
  else
    record_skip_or_fail "ENV-MINGW" "Missing host MinGW prerequisites: ${missing_mingw[*]} (CARGO_HOME=${CARGO_HOME_EFF:-<unset>})"
  fi

  # ENV-NIX
  if command -v nix-instantiate >/dev/null 2>&1; then
    if [[ -f "$REPO_ROOT/devenv.nix" ]]; then
      nix_out="$TMP_DIR/nix.log"
      nix_rc=0
      nix-instantiate --parse "$REPO_ROOT/devenv.nix" >"$nix_out" 2>&1 || nix_rc=$?
      if [[ "$nix_rc" -eq 0 ]]; then
        echo "[PASS] ENV-NIX: nix-instantiate --parse devenv.nix succeeded"
        PASS_COUNT=$((PASS_COUNT + 1))
      else
        cat "$nix_out"
        echo "[FAIL] ENV-NIX: nix-instantiate --parse devenv.nix failed (rc=${nix_rc})"
        FAIL_COUNT=$((FAIL_COUNT + 1))
      fi
    else
      echo "[FAIL] ENV-NIX: missing $REPO_ROOT/devenv.nix"
      FAIL_COUNT=$((FAIL_COUNT + 1))
    fi
  elif command -v devenv >/dev/null 2>&1; then
    if [[ ! -f "$REPO_ROOT/devenv.nix" ]]; then
      echo "[FAIL] ENV-NIX: missing $REPO_ROOT/devenv.nix"
      FAIL_COUNT=$((FAIL_COUNT + 1))
    else
      dv_out="$TMP_DIR/devenv.log"
      dv_rc=0
      devenv version >"$dv_out" 2>&1 || dv_rc=$?
      if [[ "$dv_rc" -eq 0 ]]; then
        dv_ver="$(head -n 1 "$dv_out")"
        echo "[PASS] ENV-NIX: devenv CLI available (${dv_ver:-ok}) and devenv.nix present"
        PASS_COUNT=$((PASS_COUNT + 1))
      else
        cat "$dv_out"
        echo "[FAIL] ENV-NIX: devenv version failed (rc=${dv_rc})"
        FAIL_COUNT=$((FAIL_COUNT + 1))
      fi
    fi
  else
    record_skip_or_fail "ENV-NIX" "Missing nix-instantiate and devenv on host PATH"
  fi

  # ENV-SHELLCHECK
  if command -v shellcheck >/dev/null 2>&1; then
    sc_out="$TMP_DIR/shellcheck.log"
    sc_rc=0
    shellcheck "$SCRIPT_DIR/run_e2e.sh" >"$sc_out" 2>&1 || sc_rc=$?
    if [[ "$sc_rc" -eq 0 ]]; then
      echo "[PASS] ENV-SHELLCHECK: shellcheck run_e2e.sh passed"
      PASS_COUNT=$((PASS_COUNT + 1))
    else
      cat "$sc_out"
      echo "[FAIL] ENV-SHELLCHECK: shellcheck run_e2e.sh failed (rc=${sc_rc})"
      FAIL_COUNT=$((FAIL_COUNT + 1))
    fi
  else
    record_skip_or_fail "ENV-SHELLCHECK" "Missing shellcheck on host PATH"
  fi

  # ENV-YAMLLINT
  if command -v yamllint >/dev/null 2>&1; then
    if [[ -f "$REPO_ROOT/.github/workflows/ci.yml" ]]; then
      yl_out="$TMP_DIR/yamllint.log"
      yl_rc=0
      yamllint -d relaxed "$REPO_ROOT/.github/workflows/ci.yml" >"$yl_out" 2>&1 || yl_rc=$?
      if [[ "$yl_rc" -eq 0 ]]; then
        echo "[PASS] ENV-YAMLLINT: yamllint passed on .github/workflows/ci.yml"
        PASS_COUNT=$((PASS_COUNT + 1))
      else
        cat "$yl_out"
        echo "[FAIL] ENV-YAMLLINT: yamllint failed on .github/workflows/ci.yml (rc=${yl_rc})"
        FAIL_COUNT=$((FAIL_COUNT + 1))
      fi
    else
      echo "[FAIL] ENV-YAMLLINT: missing $REPO_ROOT/.github/workflows/ci.yml"
      FAIL_COUNT=$((FAIL_COUNT + 1))
    fi
  else
    record_skip_or_fail "ENV-YAMLLINT" "Missing yamllint on host PATH"
  fi
fi

echo "SUMMARY: PASS=${PASS_COUNT} FAIL=${FAIL_COUNT} SKIP=${SKIP_COUNT}"

if [[ "$FAIL_COUNT" -eq 0 && "$PASS_COUNT" -gt 0 ]]; then
  exit 0
fi
exit 1
