"""Parser regression tests for Rust and Nix lexers/scanners (4 tests)."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

_E2E_DIR = Path(__file__).resolve().parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks.common import CheckContext  # noqa: E402
from checks.self_check_helpers import COMPLIANT_DEVENV_NIX, RegressionTestCase  # noqa: E402


class ParserRegressionsTestSuite(RegressionTestCase):
    """Regression coverage for Challenger Parsers D1-D6."""

    def test_parsers_d1_rust_escaped_single_quote_char_literals(self) -> None:
        from checks.common import find_ungated_unsafe_and_extern, strip_rust_comments_and_strings
        from checks import tier2_structural

        samples = [
            "fn f(c: char) -> bool { matches!(c, '\\''|'\"') }\npub fn bad() { unsafe { boom(); } todo!(); std::env::set_var(\"A\", \"B\"); }",
            "let a = ['\\'','\"']; unsafe { boom(); } todo!(); std::env::set_var(\"A\", \"B\");",
            "let a = (b'\\'','\"'); unsafe { boom(); } todo!();",
        ]
        for src in samples:
            cleaned = strip_rust_comments_and_strings(src)
            issues, _ = find_ungated_unsafe_and_extern(cleaned)
            self.assertTrue(issues, f"Expected unsafe finding for: {src!r}\ncleaned={cleaned!r}")
            self.assertIn("todo!()", cleaned)

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            lib = repo / "crates" / "emumble-core" / "src" / "lib.rs"
            lib.write_text(samples[0] + "\n", encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f1_03(CheckContext(repo_root=repo)).status, "FAIL")
            vdo_lib = repo / "crates" / "emumble-vdo" / "src" / "lib.rs"
            vdo_lib.write_text(samples[1] + "\n", encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f3_01(CheckContext(repo_root=repo)).status, "FAIL")

    def test_parsers_d2_t2_f1_03_use_aliases_and_globs(self) -> None:
        from checks import tier2_structural

        bad_snippets = [
            'use std::env as e;\npub fn f() { unsafe { e::set_var("A", "B"); } }\n',
            'use std::env::{self as e};\npub fn f() { unsafe { e::remove_var("A"); } }\n',
            'use std::{fs, env as e};\npub fn f() { unsafe { e::set_var("A", "B"); } }\n',
            'use std::{env::{self, set_var}};\npub fn f() {}\n',
            'use std::env::*;\npub fn f() { unsafe { set_var("A", "B"); } }\n',
            'use std::env::*;\npub fn f() { unsafe { remove_var("A"); } }\n',
        ]
        for idx, code in enumerate(bad_snippets):
            with tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp) / "repo"
                self._write_minimal_static_repo(repo)
                (repo / "crates" / "emumble-core" / "src" / "lib.rs").write_text(code, encoding="utf-8")
                res = tier2_structural.check_t2_f1_03(CheckContext(repo_root=repo))
                self.assertEqual(res.status, "FAIL", f"snippet {idx} bypassed T2-F1-03: {code!r}")

        # Unused underscore discard should pass
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            (repo / "crates" / "emumble-core" / "src" / "lib.rs").write_text(
                "use std::env::{self, set_var as _};\npub fn ok() {}\n",
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f1_03(CheckContext(repo_root=repo)).status, "PASS")

    def test_parsers_d3_cfg_predicates_stacked_attrs_and_mod_paths(self) -> None:
        from checks.common import (
            find_ungated_unsafe_and_extern,
            is_module_gated_by_parent,
            module_prefix_for_file,
            strip_rust_cfg_test_blocks,
            strip_rust_comments_and_strings,
        )
        from checks import tier2_structural

        # D3a: any(test, ...) and #![cfg(any(test, feature = "default"))] must NOT be stripped
        c1, _, wt1 = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#[cfg(any(test, target_os = "linux"))]\npub fn prod() { todo!(); }\n')
        )
        self.assertFalse(wt1)
        self.assertIn("todo!()", c1)

        _, _, wt2 = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#![cfg(any(test, feature = "default"))]\npub fn prod() { todo!(); }\n')
        )
        self.assertFalse(wt2)

        c3, _, _ = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#[cfg(not(all(not(test), windows)))]\npub fn prod() { todo!(); }\n')
        )
        self.assertIn("todo!()", c3)

        c4, _, _ = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#[cfg(not(not(test)))]\nfn only_test() { todo!(); }\n')
        )
        self.assertNotIn("todo!()", c4)

        # D3b: target_os tautologies and bogus OS names must NOT gate unsafe
        for bad_cfg in (
            '#[cfg(any(target_os = "linux", not(target_os = "linux")))]\nunsafe extern "C" { fn always(); }\n',
            '#[cfg(not(target_os = "no_such_os"))]\nunsafe { always(); }\n',
            '#[cfg(target_os = "no_such_os")]\nunsafe { never(); }\n',
            '#[cfg(any(target_os = "linux", feature = "default"))]\nunsafe { leaky(); }\n',
        ):
            issues, _ = find_ungated_unsafe_and_extern(strip_rust_comments_and_strings(bad_cfg))
            self.assertTrue(issues, f"Expected ungated unsafe/extern for {bad_cfg!r}")

        for good_cfg in (
            '#[cfg(target_os = "linux")]\nunsafe { ok(); }\n',
            '#[cfg(all(unix, not(target_os = "windows")))]\nunsafe { ok(); }\n',
        ):
            issues, _ = find_ungated_unsafe_and_extern(strip_rust_comments_and_strings(good_cfg))
            self.assertEqual(issues, [], f"Expected gated unsafe for {good_cfg!r}")

        # D3c: stacked #[cfg(target_os = "linux")] + #[cfg(test)] must NOT dangle target_os onto next item
        stacked = (
            '#[cfg(target_os = "linux")]\n'
            '#[cfg(test)]\n'
            'fn t() {}\n'
            'pub fn bad() { unsafe { boom(); } }\n'
        )
        no_test, _, _ = strip_rust_cfg_test_blocks(strip_rust_comments_and_strings(stacked))
        issues, _ = find_ungated_unsafe_and_extern(no_test)
        self.assertEqual(len(issues), 1)
        self.assertEqual(issues[0][0], 4)

        # D3d: path-qualified module gating (and Rust 2018+ parent <mod>.rs)
        self.assertFalse(is_module_gated_by_parent(("helpers.rs",), {"sub/helpers"}))
        self.assertTrue(is_module_gated_by_parent(("sub", "sub_tests.rs"), {"sub/sub_tests"}))
        self.assertEqual(module_prefix_for_file(("platform.rs",)), "platform")
        self.assertTrue(is_module_gated_by_parent(("platform", "linux_impl.rs"), {"platform/linux_impl"}))

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            sub = repo / "crates" / "emumble-vdo" / "src" / "sub"
            sub.mkdir(parents=True)
            (repo / "crates" / "emumble-vdo" / "src" / "lib.rs").write_text("pub mod sub;\n", encoding="utf-8")
            (sub / "mod.rs").write_text("#[cfg(test)]\nmod helpers;\n#[cfg(test)]\nmod sub_tests;\n", encoding="utf-8")
            (sub / "sub_tests.rs").write_text("pub fn t() { todo!(); }\n", encoding="utf-8")
            (sub / "helpers.rs").write_text("pub fn h() { todo!(); }\n", encoding="utf-8")
            # Root helpers.rs is NOT test-gated!
            (repo / "crates" / "emumble-vdo" / "src" / "helpers.rs").write_text("pub fn prod() { todo!(); }\n", encoding="utf-8")
            res = tier2_structural.check_t2_f3_01(CheckContext(repo_root=repo))
            self.assertEqual(res.status, "FAIL")
            self.assertIn("helpers.rs", res.details)
            self.assertNotIn("sub_tests.rs", res.details)

    def test_parsers_d4_d5_d6_nix_lexer_inherit_dups_and_decoys(self) -> None:
        from checks.common import NixSyntaxError, lex_nix, parse_nix_file
        from checks import tier1_structural, tier2_structural, tier3_structural

        # D4: ''\ escapes
        toks_nl = lex_nix("''line1''\\nline2''")
        self.assertEqual([t.value for t in toks_nl if t.kind == "STR"], ["line1\nline2"])
        toks_esc = lex_nix("''echo ''\\${FOO:-bar}''")
        self.assertEqual([t.kind for t in toks_esc], ["STR"])
        toks_q = lex_nix("''echo ''\\'' \"hi''")
        self.assertEqual([t.kind for t in toks_q], ["STR"])

        # D5a: split duplicate detection across env.FOO and env = { FOO = ...; }
        for bad_dup in (
            '{ pkgs }: { env.FFMPEG_DIR = "a"; env = { FFMPEG_DIR = "b"; }; }',
            '{ pkgs }: { env = { FFMPEG_DIR = "b"; }; env.FFMPEG_DIR = "a"; }',
            '{ pkgs }: { env.A.B = "1"; env.A = { B = "2"; }; }',
        ):
            s = parse_nix_file(bad_dup)
            self.assertTrue(s.duplicate_keys, f"Expected duplicate_keys for {bad_dup!r}")

        # D5b: inherit (pkgs) FOO BAR; must NOT skip FOO
        s_inh = parse_nix_file("{ pkgs }: { env = { inherit (pkgs) LIBCLANG_PATH LD_LIBRARY_PATH; }; }")
        self.assertIn(("env", "LIBCLANG_PATH"), s_inh.top_attrs)
        self.assertIn(("env", "LD_LIBRARY_PATH"), s_inh.top_attrs)

        # D5c: malformed missing ';' and empty RHS rejected
        for bad_syn in (
            "{ pkgs }: { packages = [ pkgs.nasm ]; a = 1 b = 2; }",
            "{ pkgs }: { a = ; }",
        ):
            with self.assertRaises(NixSyntaxError):
                parse_nix_file(bad_syn)

        # D6: string decoys rejected, shell comments ignored, env = rec/let..in supported
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            (repo / "devenv.nix").write_text(
                '{ pkgs }: { packages = with pkgs; [ "ffmpeg.dev" \'\'libpulseaudio\'\' ]; '
                "enterShell = ''\n  # FFMPEG_DIR is NOT set\n  # PKG_CONFIG_ALLOW_CROSS is NOT set\n''; "
                "enterTest = ''\n  # TODO: rustc pkg-config x86_64-w64-mingw32-gcc protoc nasm\n''; }\n",
                encoding="utf-8",
            )
            ctx = CheckContext(repo_root=repo)
            self.assertEqual(tier1_structural.check_t1_f6_01(ctx).status, "FAIL")
            self.assertEqual(tier1_structural.check_t1_f6_02(ctx).status, "FAIL")
            self.assertEqual(tier1_structural.check_t1_f7_03(ctx).status, "FAIL")
            self.assertEqual(tier2_structural.check_t2_f6_04(ctx).status, "FAIL")

            # rec { ... } and let ... in { ... } for env
            for env_block in (
                COMPLIANT_DEVENV_NIX.replace("  env = {", "  env = rec {"),
                COMPLIANT_DEVENV_NIX.replace("  env = {", '  env = let ff = "/opt/ffmpeg-mingw"; in {').replace(
                    'FFMPEG_DIR = "/opt/ffmpeg-mingw";', "FFMPEG_DIR = ff;"
                ),
            ):
                (repo / "devenv.nix").write_text(env_block, encoding="utf-8")
                self.assertEqual(tier1_structural.check_t1_f6_04(ctx).status, "PASS")
                self.assertEqual(tier2_structural.check_t2_f6_03(ctx).status, "PASS")
                self.assertEqual(tier1_structural.check_t1_f7_02(ctx).status, "PASS")
                self.assertEqual(tier1_structural.check_t1_f7_03(ctx).status, "PASS")
                self.assertEqual(tier3_structural.check_t3_08(ctx).status, "PASS")


if __name__ == "__main__":
    unittest.main()
