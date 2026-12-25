#!/usr/bin/env bash
# Conditional environment toolchain and linter probes for run_e2e.sh.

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

probe_env_mingw() {
  local -a missing_mingw=()
  local has_win_target=0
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

  local prebuilt_nasm_val="${AWS_LC_SYS_PREBUILT_NASM:-}"
  prebuilt_nasm_val="${prebuilt_nasm_val#"${prebuilt_nasm_val%%[![:space:]]*}"}"
  prebuilt_nasm_val="${prebuilt_nasm_val%"${prebuilt_nasm_val##*[![:space:]]}"}"
  local prebuilt_nasm_lc="${prebuilt_nasm_val,,}"
  local has_prebuilt_nasm=0
  case "$prebuilt_nasm_lc" in
    1|true|yes) has_prebuilt_nasm=1 ;;
    *) has_prebuilt_nasm=0 ;;
  esac
  if ! command -v nasm >/dev/null 2>&1 && [[ "$has_prebuilt_nasm" -eq 0 ]]; then
    missing_mingw+=("nasm")
  fi

  if [[ ${#missing_mingw[@]} -eq 0 ]]; then
    local mingw_out="$TMP_DIR/mingw.log"
    local mingw_rc=0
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
}

probe_env_nix() {
  if command -v nix-instantiate >/dev/null 2>&1; then
    if [[ -f "$REPO_ROOT/devenv.nix" ]]; then
      local nix_out="$TMP_DIR/nix.log"
      local nix_rc=0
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
      local dv_out="$TMP_DIR/devenv.log"
      local dv_rc=0
      devenv version >"$dv_out" 2>&1 || dv_rc=$?
      if [[ "$dv_rc" -eq 0 ]]; then
        local dv_ver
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
}

probe_env_shellcheck() {
  if command -v shellcheck >/dev/null 2>&1; then
    local sc_out="$TMP_DIR/shellcheck.log"
    local sc_rc=0
    shellcheck -x "$SCRIPT_DIR/run_e2e.sh" >"$sc_out" 2>&1 || sc_rc=$?
    if [[ "$sc_rc" -eq 0 ]]; then
      echo "[PASS] ENV-SHELLCHECK: shellcheck run_e2e.sh (with sourced scripts) passed"
      PASS_COUNT=$((PASS_COUNT + 1))
    else
      cat "$sc_out"
      echo "[FAIL] ENV-SHELLCHECK: shellcheck run_e2e.sh (with sourced scripts) failed (rc=${sc_rc})"
      FAIL_COUNT=$((FAIL_COUNT + 1))
    fi
  else
    record_skip_or_fail "ENV-SHELLCHECK" "Missing shellcheck on host PATH"
  fi
}

probe_env_yamllint() {
  if command -v yamllint >/dev/null 2>&1; then
    if [[ -f "$REPO_ROOT/.github/workflows/ci.yml" ]]; then
      local yl_out="$TMP_DIR/yamllint.log"
      local yl_rc=0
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
}

run_all_env_probes() {
  echo "=== Environment-Conditional Toolchain & Linter Probes ==="
  probe_env_mingw
  probe_env_nix
  probe_env_shellcheck
  probe_env_yamllint
}
