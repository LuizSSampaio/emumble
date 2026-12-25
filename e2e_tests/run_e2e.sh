#!/usr/bin/env bash
# shellcheck source-path=SCRIPTDIR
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

# shellcheck source=scripts/cli.sh
source "$SCRIPT_DIR/scripts/cli.sh"
# shellcheck source=scripts/rust_runner.sh
source "$SCRIPT_DIR/scripts/rust_runner.sh"
# shellcheck source=scripts/env_probes.sh
source "$SCRIPT_DIR/scripts/env_probes.sh"

parse_cli_args "$@"

if [[ "$SHOW_LIST" -eq 1 ]]; then
  print_check_list
  exit 0
fi

resolve_selected_tiers

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

PASS_COUNT=0
FAIL_COUNT=0
SKIP_COUNT=0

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
  run_tier_structural_checks "$t"
  if [[ "$STRUCTURAL_ONLY" -eq 0 ]]; then
    run_tier_rust_e2e_tests "$t"
  fi
done

if [[ "$RUN_ENV_PROBES" -eq 1 ]]; then
  run_all_env_probes
fi

echo "SUMMARY: PASS=${PASS_COUNT} FAIL=${FAIL_COUNT} SKIP=${SKIP_COUNT}"

if [[ "$FAIL_COUNT" -eq 0 && "$PASS_COUNT" -gt 0 ]]; then
  exit 0
fi
exit 1
