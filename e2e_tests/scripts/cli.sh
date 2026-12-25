#!/usr/bin/env bash
# CLI argument parsing, tier validation, and --list output helpers for run_e2e.sh.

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

parse_cli_args() {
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
        local val="${1#--tier=}"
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
}

print_check_list() {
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
}

resolve_selected_tiers() {
  if [[ "$RUN_ALL" -eq 1 || ${#SELECTED_TIERS[@]} -eq 0 ]]; then
    SELECTED_TIERS=(1 2 3 4)
    return
  fi

  local -a dedup_tiers=()
  local t dt seen
  for t in "${SELECTED_TIERS[@]}"; do
    seen=0
    for dt in "${dedup_tiers[@]+"${dedup_tiers[@]}"}"; do
      if [[ "$dt" == "$t" ]]; then
        seen=1
        break
      fi
    done
    if [[ "$seen" -eq 0 ]]; then
      dedup_tiers+=("$t")
    fi
  done
  SELECTED_TIERS=("${dedup_tiers[@]}")
}
