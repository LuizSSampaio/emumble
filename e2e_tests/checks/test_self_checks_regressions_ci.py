"""CI, YAML, and secondary Nix regression tests (2 tests)."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

_E2E_DIR = Path(__file__).resolve().parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks.common import CheckContext  # noqa: E402
from checks.self_check_helpers import (  # noqa: E402
    COMPLIANT_CI_YML,
    COMPLIANT_DEVENV_NIX,
    RegressionTestCase,
)


class CiRegressionsTestSuite(RegressionTestCase):
    """Regression coverage for Secondary #1-#3 and Challenger Parsers D7-D11."""

    def test_secondary_1_2_lowercase_x11_and_let_mingw_prefix(self) -> None:
        from checks import tier1_structural, tier2_structural, tier3_structural
        from checks.common import expand_nix_expr_tokens, parse_nix_file

        modern_nix = (
            COMPLIANT_DEVENV_NIX
            .replace(
                "  # Runtime libraries loaded via dlopen\n",
                "  mingwPkgs = pkgs.pkgsCross.mingw-msvcrt-x86_64;\n  # Runtime libraries loaded via dlopen\n",
            )
            .replace("xorg.libX11", "libx11")
            .replace("xorg.libXext", "libxext")
            .replace("xorg.libXfixes", "libxfixes")
            .replace("xorg.libXrandr", "libxrandr")
            .replace("xorg.libXcomposite", "libxcomposite")
            .replace("xorg.libXcursor", "libxcursor")
            .replace("xorg.libXi", "libxi")
            .replace("xorg.libxcb", "libxcb")
            .replace("pkgsCross.mingwW64.stdenv.cc", "mingwPkgs.stdenv.cc")
            .replace("pkgs.pkgsCross.mingwW64.stdenv.cc", "mingwPkgs.stdenv.cc")
        )
        summary = parse_nix_file(modern_nix)
        expanded = expand_nix_expr_tokens(summary.top_attrs[("packages",)], summary.let_bindings)
        joined_tokens = " ".join(t.value for t in expanded)
        self.assertIn("mingw-msvcrt-x86_64", joined_tokens)

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            (repo / "devenv.nix").write_text(modern_nix, encoding="utf-8")
            ctx = CheckContext(repo_root=repo)
            self.assertEqual(tier1_structural.check_t1_f6_03(ctx).status, "PASS")
            self.assertEqual(tier2_structural.check_t2_f6_03(ctx).status, "PASS")
            self.assertEqual(tier1_structural.check_t1_f7_02(ctx).status, "PASS")
            self.assertEqual(tier2_structural.check_t2_f6_01(ctx).status, "PASS")
            # Direct static sub-check of T3-08 ingredients (no Cargo invocation)
            self.assertEqual(summary.duplicate_keys, [])
            self.assertEqual(tier1_structural.check_t1_f7_03(ctx).status, "PASS")

        # Repeated let-bound prefix in same list must expand BOTH occurrences
        dup_use_nix = """{ pkgs }:
let
  mingwPkgs = pkgs.pkgsCross.mingw-msvcrt-x86_64;
in {
  packages = [ mingwPkgs.foo mingwPkgs.stdenv.cc ];
}
"""
        s2 = parse_nix_file(dup_use_nix)
        e2 = [t.value for t in expand_nix_expr_tokens(s2.top_attrs[("packages",)], s2.let_bindings)]
        self.assertEqual(e2.count("mingw-msvcrt-x86_64"), 2)
        self.assertIn("cc", e2)
        # Keep reference check quiet
        _ = tier3_structural

    def test_parsers_d7_d8_d9_d10_d11_yaml_and_ci_checks(self) -> None:
        from checks.common import YamlParseError, parse_yaml_subset
        from checks import tier1_structural, tier2_structural

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            no_ruby = self._no_ruby_path(tmp_path)
            repo = tmp_path / "repo"
            self._write_minimal_static_repo(repo)
            ci_file = repo / ".github" / "workflows" / "ci.yml"
            ctx = CheckContext(repo_root=repo, env={"PATH": no_ruby})

            # D11: adjacent quoted YAML scalars rejected without ruby
            for bad_yaml in ('name: "foo" "bar"\n', "name: 'foo' 'bar'\n"):
                with self.assertRaises(YamlParseError):
                    parse_yaml_subset(bad_yaml)
                ci_file.write_text(bad_yaml + COMPLIANT_CI_YML.split("\n", 1)[1], encoding="utf-8")
                self.assertEqual(tier1_structural.check_t1_f8_01(ctx).status, "FAIL")
                self.assertEqual(tier2_structural.check_t2_f8_01(ctx).status, "FAIL")

            # D7: ubuntu-latest running only --target=x86_64-pc-windows-gnu has NO Linux job
            ci_file.write_text(
                "name: CI\non: [push, pull_request]\njobs:\n  win:\n    runs-on: ubuntu-latest\n"
                "    steps:\n      - run: cargo check --workspace --target=x86_64-pc-windows-gnu\n",
                encoding="utf-8",
            )
            self.assertEqual(tier1_structural.check_t1_f8_04(ctx).status, "FAIL")

            # D8: continue-on-error: ${{ true }}, || exit 0, ; exit 0, || : # ignore, || echo, set +e
            for bad_clause in (
                ("        continue-on-error: ${{ true }}\n", True),
                ("cargo test --workspace || exit 0", False),
                ("cargo test --workspace; exit 0", False),
                ("cargo test --workspace || : # ignore", False),
                ('cargo test --workspace || echo "ignored"', False),
                ("set +e\n          cargo test --workspace", False),
            ):
                if bad_clause[1]:
                    txt = COMPLIANT_CI_YML.replace("      - name: Clippy\n", "      - name: Clippy\n" + bad_clause[0])
                else:
                    txt = COMPLIANT_CI_YML.replace("cargo test --workspace", bad_clause[0])
                ci_file.write_text(txt, encoding="utf-8")
                self.assertEqual(tier2_structural.check_t2_f8_02(ctx).status, "FAIL", f"bypass: {bad_clause[0]!r}")

            # D8 comment should NOT false-fail
            ci_file.write_text(COMPLIANT_CI_YML + "\n      # never do cargo test --workspace || true\n", encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f8_02(ctx).status, "PASS")

            # Secondary #3 & D9: YAML comments ignored, --allow=warnings/--allow warnings/RUSTFLAGS="" caught
            ci_file.write_text("# Never pass -A warnings or --cap-lints=allow\n" + COMPLIANT_CI_YML, encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f8_04(ctx).status, "PASS")

            for bad_f8_04 in (
                COMPLIANT_CI_YML.replace("-D warnings", "--allow=warnings"),
                COMPLIANT_CI_YML.replace("-D warnings", "--allow warnings"),
                "env:\n  RUSTFLAGS: \"-D warnings\"\n" + COMPLIANT_CI_YML.replace(
                    "cargo clippy --workspace --all-targets -- -D warnings",
                    'RUSTFLAGS="" cargo clippy --workspace --all-targets',
                ),
            ):
                ci_file.write_text(bad_f8_04, encoding="utf-8")
                self.assertEqual(tier2_structural.check_t2_f8_04(ctx).status, "FAIL")

            # D10: echo spoofing, # nasm comment, e2e skip bypass, --exclude, working-directory, e2e clippy
            ci_file.write_text(
                COMPLIANT_CI_YML.replace("cargo test --workspace", 'echo "cargo test --workspace"'),
                encoding="utf-8",
            )
            self.assertEqual(tier1_structural.check_t1_f8_03(ctx).status, "FAIL")
            self.assertEqual(tier2_structural.check_t2_f8_05(ctx).status, "FAIL")

            ci_file.write_text(
                COMPLIANT_CI_YML
                .replace('      AWS_LC_SYS_PREBUILT_NASM: "1"\n', "")
                .replace("gcc-mingw-w64-x86-64 nasm", "gcc-mingw-w64-x86-64\n          # nasm not installed"),
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f8_03(ctx).status, "FAIL")

            for bad_f8_05 in (
                COMPLIANT_CI_YML + "      - run: cargo test -p emumble-core -- --skip e2e_tests\n",
                COMPLIANT_CI_YML.replace("cargo test --workspace", "cargo test --workspace --exclude emumble-app"),
                COMPLIANT_CI_YML.replace(
                    "      - name: Workspace tests\n        run: cargo test --workspace",
                    "      - name: Workspace tests\n        working-directory: crates/emumble-app\n        run: cargo test --workspace",
                ),
            ):
                ci_file.write_text(bad_f8_05, encoding="utf-8")
                self.assertEqual(tier2_structural.check_t2_f8_05(ctx).status, "FAIL")

            ci_file.write_text(
                COMPLIANT_CI_YML.replace(
                    "      - name: Workspace tests\n",
                    "      - name: E2E clippy\n        run: cargo clippy --manifest-path e2e_tests/Cargo.toml --all-targets -- -D warnings\n      - name: Workspace tests\n",
                ),
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f8_05(ctx).status, "PASS")


if __name__ == "__main__":
    unittest.main()
