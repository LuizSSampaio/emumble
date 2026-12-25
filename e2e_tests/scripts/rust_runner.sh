#!/usr/bin/env bash
# Per-tier Python structural check and Rust opaque-box E2E test execution helpers.

run_tier_structural_checks() {
  local t="$1"
  echo "=== Tier ${t}: Python Structural Checks ==="
  local tier_json="$TMP_DIR/tier_${t}.json"
  local -a py_args=(
    --tier "$t"
    --repo-root "$REPO_ROOT"
    --json-out "$tier_json"
  )
  if [[ "$STRUCTURAL_ONLY" -eq 1 ]]; then
    py_args+=(--structural-only)
  fi
  if [[ "$STRICT_ENV" == "1" ]]; then
    py_args+=(--strict-env)
  fi

  local py_rc=0
  PYTHONPATH="$SCRIPT_DIR" python3 -B "$SCRIPT_DIR/checks/__init__.py" "${py_args[@]}" || py_rc=$?

  if [[ -f "$tier_json" ]]; then
    local t_pass t_fail t_skip
    read -r t_pass t_fail t_skip < <(
      python3 -B - "$tier_json" <<'PYEOF'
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
}

run_tier_rust_e2e_tests() {
  local t="$1"
  echo "=== Tier ${t}: Rust Opaque-Box E2E Tests (e2e_t${t}_) ==="
  if [[ ! -f "$E2E_MANIFEST" ]]; then
    echo "[FAIL] RUST-E2E-T${t}: missing $E2E_MANIFEST (cannot execute e2e_t${t}_* integration tests)"
    FAIL_COUNT=$((FAIL_COUNT + 1))
    return
  fi

  local cargo_out="$TMP_DIR/cargo_e2e_t${t}.log"
  local cargo_rc=0
  cargo test --manifest-path "$E2E_MANIFEST" -- "e2e_t${t}_" >"$cargo_out" 2>&1 || cargo_rc=$?
  cat "$cargo_out"
  if [[ "$cargo_rc" -ne 0 ]]; then
    echo "[FAIL] RUST-E2E-T${t}: cargo test failed with exit code ${cargo_rc}"
    FAIL_COUNT=$((FAIL_COUNT + 1))
    return
  fi

  local passed_rust
  passed_rust=$(
    python3 -B - "$cargo_out" <<'PYEOF'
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
}
