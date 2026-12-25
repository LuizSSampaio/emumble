"""Shared helpers, parsers, lexers, and data structures for E2E structural checks.

Strictly uses Python 3.12 standard library only (plus optional `ruby -ryaml`
syntax cross-check when `ruby` is installed on PATH).
"""

from __future__ import annotations

import itertools
import json
import os
import re
import shutil
import subprocess
import tomllib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Literal, Mapping


StatusType = Literal["PASS", "FAIL", "SKIP"]

EXPECTED_WORKSPACE_CRATES: tuple[str, ...] = (
    "emumble-core",
    "emumble-mumble",
    "emumble-audio",
    "emumble-media",
    "emumble-vdo",
    "emumble-app",
)

DOMAIN_CRATES: tuple[str, ...] = (
    "emumble-mumble",
    "emumble-audio",
    "emumble-media",
    "emumble-vdo",
)

RUNE_PINNED_REV = "974a6c17c2a99c0d04e817ebe3fb7d29394bd37b"
RUNE_REPO_SUBSTR = "github.com/anomalyco/rune"


@dataclass(frozen=True)
class CheckResult:
    check_id: str
    tier: int
    feature: str
    status: StatusType
    summary: str
    details: str = ""

    def format_line(self) -> str:
        return f"[{self.status}] {self.check_id} ({self.feature}): {self.summary}"

    def to_dict(self) -> dict[str, Any]:
        return {
            "check_id": self.check_id,
            "tier": self.tier,
            "feature": self.feature,
            "status": self.status,
            "summary": self.summary,
            "details": self.details,
        }


@dataclass(frozen=True)
class CmdResult:
    returncode: int
    stdout: str
    stderr: str
    timed_out: bool = False

    @property
    def combined(self) -> str:
        parts = [p for p in (self.stdout.strip(), self.stderr.strip()) if p]
        return "\n".join(parts)


@dataclass
class CheckContext:
    repo_root: Path
    strict_env: bool = False
    structural_only: bool = False
    env: Mapping[str, str] | None = None
    _metadata_cache: dict[str, Any] | None = field(default=None, init=False, repr=False)
    _metadata_err: str | None = field(default=None, init=False, repr=False)
    _metadata_loaded: bool = field(default=False, init=False, repr=False)
    _metadata_no_deps_cache: dict[str, Any] | None = field(default=None, init=False, repr=False)
    _metadata_no_deps_err: str | None = field(default=None, init=False, repr=False)
    _metadata_no_deps_loaded: bool = field(default=False, init=False, repr=False)

    def make_result(
        self,
        check_id: str,
        tier: int,
        feature: str,
        status: StatusType,
        summary: str,
        details: str = "",
    ) -> CheckResult:
        final_status: StatusType = status
        final_summary = summary
        if status == "SKIP" and self.strict_env:
            final_status = "FAIL"
            final_summary = f"[strict-env] {summary}"
        return CheckResult(
            check_id=check_id,
            tier=tier,
            feature=feature,
            status=final_status,
            summary=final_summary,
            details=details,
        )

    def build_env(self, extra: Mapping[str, str] | None = None) -> dict[str, str]:
        base = dict(self.env) if self.env is not None else dict(os.environ)
        if extra:
            base.update(extra)
        return base

    def which(self, tool: str) -> str | None:
        env = self.build_env()
        return shutil.which(tool, path=env.get("PATH"))

    def cargo_home(self) -> Path:
        env = self.build_env()
        val = env.get("CARGO_HOME")
        if val:
            return Path(val)
        home = env.get("HOME") or str(Path.home())
        return Path(home) / ".cargo"

    def run(
        self,
        cmd: list[str],
        cwd: Path | None = None,
        extra_env: Mapping[str, str] | None = None,
        timeout: float = 180.0,
    ) -> CmdResult:
        return run_cmd(
            cmd,
            cwd=cwd or self.repo_root,
            env=self.build_env(extra_env),
            timeout=timeout,
        )

    def get_metadata(self, no_deps: bool = False) -> tuple[dict[str, Any] | None, str | None]:
        if no_deps and self._metadata_no_deps_loaded:
            return self._metadata_no_deps_cache, self._metadata_no_deps_err
        if not no_deps and self._metadata_loaded:
            return self._metadata_cache, self._metadata_err

        manifest = self.repo_root / "Cargo.toml"
        if not manifest.is_file():
            err = f"Missing root Cargo.toml at {manifest}"
            if no_deps:
                self._metadata_no_deps_loaded = True
                self._metadata_no_deps_err = err
            else:
                self._metadata_loaded = True
                self._metadata_err = err
            return None, err

        cmd = ["cargo", "metadata", "--manifest-path", str(manifest), "--format-version", "1"]
        if no_deps:
            cmd.append("--no-deps")

        res = self.run(cmd, timeout=120.0)
        data: dict[str, Any] | None = None
        err: str | None = None
        if res.timed_out:
            err = f"cargo metadata timed out: {res.combined}"
        elif res.returncode != 0:
            err = f"cargo metadata failed (rc={res.returncode}): {res.combined}"
        else:
            try:
                parsed = json.loads(res.stdout)
                if not isinstance(parsed, dict):
                    err = "cargo metadata output was not a JSON object"
                else:
                    data = parsed
            except json.JSONDecodeError as exc:
                err = f"cargo metadata emitted invalid JSON: {exc}"

        if no_deps:
            self._metadata_no_deps_cache = data
            self._metadata_no_deps_err = err
            self._metadata_no_deps_loaded = True
        else:
            self._metadata_cache = data
            self._metadata_err = err
            self._metadata_loaded = True
        return data, err


def run_cmd(
    cmd: list[str],
    cwd: Path,
    env: Mapping[str, str] | None = None,
    timeout: float = 180.0,
) -> CmdResult:
    try:
        proc = subprocess.run(
            cmd,
            cwd=str(cwd),
            env=dict(env) if env is not None else None,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            check=False,
            timeout=timeout,
        )
        return CmdResult(
            returncode=proc.returncode,
            stdout=proc.stdout or "",
            stderr=proc.stderr or "",
            timed_out=False,
        )
    except subprocess.TimeoutExpired as exc:
        out = exc.stdout.decode("utf-8", errors="replace") if isinstance(exc.stdout, bytes) else (exc.stdout or "")
        err = exc.stderr.decode("utf-8", errors="replace") if isinstance(exc.stderr, bytes) else (exc.stderr or "")
        return CmdResult(
            returncode=124,
            stdout=out,
            stderr=f"{err}\nTimed out after {timeout}s".strip(),
            timed_out=True,
        )
    except OSError as exc:
        return CmdResult(
            returncode=127,
            stdout="",
            stderr=f"Failed to execute {cmd[0]}: {exc}",
            timed_out=False,
        )


def load_toml(path: Path) -> tuple[dict[str, Any] | None, str | None]:
    if not path.is_file():
        return None, f"Missing file: {path}"
    try:
        with path.open("rb") as fh:
            data = tomllib.load(fh)
        if not isinstance(data, dict):
            return None, f"TOML root is not a table in {path}"
        return data, None
    except (OSError, tomllib.TOMLDecodeError) as exc:
        return None, f"Failed to parse TOML {path}: {exc}"


def build_metadata_maps(
    metadata: dict[str, Any],
) -> tuple[dict[str, dict[str, Any]], dict[str, dict[str, Any]], dict[str, dict[str, Any]]]:
    id_to_pkg: dict[str, dict[str, Any]] = {}
    for pkg in metadata.get("packages", []):
        if isinstance(pkg, dict) and "id" in pkg:
            id_to_pkg[pkg["id"]] = pkg

    ws_name_to_pkg: dict[str, dict[str, Any]] = {}
    for member_id in metadata.get("workspace_members", []):
        pkg = id_to_pkg.get(member_id)
        if pkg is not None:
            ws_name_to_pkg[pkg["name"]] = pkg

    id_to_node: dict[str, dict[str, Any]] = {}
    resolve = metadata.get("resolve") or {}
    if isinstance(resolve, dict):
        for node in resolve.get("nodes", []):
            if isinstance(node, dict) and "id" in node:
                id_to_node[node["id"]] = node

    return id_to_pkg, ws_name_to_pkg, id_to_node


def reachable_pkg_ids(
    start_id: str,
    id_to_node: dict[str, dict[str, Any]],
    only_normal: bool = False,
) -> set[str]:
    visited: set[str] = set()
    stack: list[str] = []

    def _enqueue_from(nid: str) -> None:
        node = id_to_node.get(nid)
        if not node:
            return
        for dep in node.get("deps", []):
            if only_normal:
                kinds = [dk.get("kind") for dk in dep.get("dep_kinds", [])]
                if kinds and None not in kinds:
                    continue
            target_id = dep.get("pkg")
            if target_id and target_id not in visited:
                visited.add(target_id)
                stack.append(target_id)

    _enqueue_from(start_id)
    while stack:
        curr = stack.pop()
        _enqueue_from(curr)
    visited.discard(start_id)
    return visited


def find_resolve_cycles(metadata: dict[str, Any]) -> list[list[str]]:
    id_to_pkg, _, id_to_node = build_metadata_maps(metadata)
    color: dict[str, int] = {}  # 0=unvisited, 1=visiting, 2=done
    path: list[str] = []
    cycles: list[list[str]] = []

    def _pkg_label(pkg_id: str) -> str:
        pkg = id_to_pkg.get(pkg_id)
        if pkg:
            return f"{pkg.get('name')}@{pkg.get('version')}"
        return pkg_id

    for start_id in id_to_node:
        if color.get(start_id, 0) != 0:
            continue
        stack: list[tuple[str, int]] = [(start_id, 0)]
        while stack:
            nid, idx = stack[-1]
            if idx == 0:
                color[nid] = 1
                path.append(nid)
            deps = id_to_node.get(nid, {}).get("deps", [])
            if idx < len(deps):
                stack[-1] = (nid, idx + 1)
                nxt = deps[idx].get("pkg")
                if not nxt:
                    continue
                nxt_color = color.get(nxt, 0)
                if nxt_color == 1:
                    cyc_start = path.index(nxt) if nxt in path else 0
                    cyc = [_pkg_label(p) for p in path[cyc_start:]] + [_pkg_label(nxt)]
                    cycles.append(cyc)
                elif nxt_color == 0 and nxt in id_to_node:
                    stack.append((nxt, 0))
            else:
                color[nid] = 2
                if path and path[-1] == nid:
                    path.pop()
                stack.pop()
    return cycles


def iter_dep_specs(toml_data: dict[str, Any]) -> list[tuple[str, str, Any]]:
    """Yield (section_name, dep_name, spec) for all dependency tables in a Cargo.toml."""
    found: list[tuple[str, str, Any]] = []
    for key in ("dependencies", "dev-dependencies", "build-dependencies"):
        table = toml_data.get(key)
        if isinstance(table, dict):
            for dep_name, spec in table.items():
                found.append((key, dep_name, spec))
    target_table = toml_data.get("target")
    if isinstance(target_table, dict):
        for target_cfg, subtables in target_table.items():
            if isinstance(subtables, dict):
                for key in ("dependencies", "dev-dependencies", "build-dependencies"):
                    table = subtables.get(key)
                    if isinstance(table, dict):
                        for dep_name, spec in table.items():
                            found.append((f"target.{target_cfg}.{key}", dep_name, spec))
    return found


def make_headless_env(tmp_dir: Path, base_env: Mapping[str, str] | None = None) -> dict[str, str]:
    """Create an isolated XDG/HOME environment with no X11/Wayland display."""
    env = dict(base_env) if base_env is not None else dict(os.environ)
    for sub in ("home", "xdg_config", "xdg_data", "xdg_state", "xdg_cache"):
        p = tmp_dir / sub
        p.mkdir(parents=True, exist_ok=True)
        os.chmod(p, 0o700)
    env["HOME"] = str(tmp_dir / "home")
    env["XDG_CONFIG_HOME"] = str(tmp_dir / "xdg_config")
    env["XDG_DATA_HOME"] = str(tmp_dir / "xdg_data")
    env["XDG_STATE_HOME"] = str(tmp_dir / "xdg_state")
    env["XDG_CACHE_HOME"] = str(tmp_dir / "xdg_cache")
    env["DISPLAY"] = ""
    env["WAYLAND_DISPLAY"] = ""
    env["RUST_LOG"] = env.get("RUST_LOG") or "info"
    for key in (
        "WAYLAND_SOCKET",
        "XDG_RUNTIME_DIR",
        "RUNE_UNIX_BACKEND",
        "WINIT_UNIX_BACKEND",
        "RUNE_DIRS_ROOT",
        "RUNE_PREFS_DIR",
    ):
        env.pop(key, None)
    return env


# ---------------------------------------------------------------------------
# Rust Lexical & Cfg Stripping Helpers
# ---------------------------------------------------------------------------

_CHAR_LIT_RE = re.compile(
    r"(?:b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|[^\n])|[^'\\\n])'"
)

_KNOWN_TARGET_OS: frozenset[str] = frozenset({
    "aix", "android", "cuda", "cygwin", "dragonfly", "emscripten", "espidf",
    "freebsd", "fuchsia", "haiku", "helenos", "hermit", "horizon", "hurd",
    "illumos", "ios", "l4re", "linux", "lynxos178", "macos", "managarm",
    "motor", "netbsd", "none", "nto", "nuttx", "openbsd", "psp", "psx",
    "redox", "rtems", "solaris", "solid_asp3", "teeos", "trusty", "tvos",
    "uefi", "unknown", "vexos", "visionos", "vita", "vxworks", "wasi",
    "watchos", "windows", "xous", "zkvm",
})


def _is_rust_ident_char(ch: str) -> bool:
    return ch.isalnum() or ch == "_"


def strip_rust_comments_and_strings(src: str) -> str:
    """Strip Rust comments (including nested /* */) and string/char literals.

    Preserves line count (`\\n`) and replaces strings with `""` and char literals
    with `' '` so code patterns like `extern "C"` become `extern ""` while
    preventing false positives inside strings/comments and keeping lifetimes
    like `'a` intact.
    """
    out: list[str] = []
    n = len(src)
    i = 0
    while i < n:
        ch = src[i]

        # Line comment
        if ch == "/" and i + 1 < n and src[i + 1] == "/":
            i += 2
            while i < n and src[i] != "\n":
                out.append(" ")
                i += 1
            continue

        # Nested block comment
        if ch == "/" and i + 1 < n and src[i + 1] == "*":
            depth = 1
            out.append("  ")
            i += 2
            while i < n and depth > 0:
                if src[i] == "/" and i + 1 < n and src[i + 1] == "*":
                    depth += 1
                    out.append("  ")
                    i += 2
                elif src[i] == "*" and i + 1 < n and src[i + 1] == "/":
                    depth -= 1
                    out.append("  ")
                    i += 2
                elif src[i] == "\n":
                    out.append("\n")
                    i += 1
                else:
                    out.append(" ")
                    i += 1
            continue

        # Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#
        raw_prefix = 0
        if i == 0 or not _is_rust_ident_char(src[i - 1]):
            if src[i : i + 2] in ("br", "cr"):
                raw_prefix = 2
            elif ch == "r":
                raw_prefix = 1
        if raw_prefix:
            j = i + raw_prefix
            hashes = 0
            while j < n and src[j] == "#":
                hashes += 1
                j += 1
            if j < n and src[j] == '"':
                j += 1
                nl_count = 0
                closing = '"' + ("#" * hashes)
                while j < n:
                    if src.startswith(closing, j):
                        j += len(closing)
                        break
                    if src[j] == "\n":
                        nl_count += 1
                    j += 1
                out.append('""' + ("\n" * nl_count))
                i = j
                continue

        # Byte or C string: b"..." or c"..."
        if src[i : i + 2] in ('b"', 'c"') and (i == 0 or not _is_rust_ident_char(src[i - 1])):
            j = i + 2
            nl_count = 0
            while j < n:
                if src[j] == "\\":
                    if j + 1 < n and src[j + 1] == "\n":
                        nl_count += 1
                    j += 2
                    continue
                if src[j] == '"':
                    j += 1
                    break
                if src[j] == "\n":
                    nl_count += 1
                j += 1
            out.append('""' + ("\n" * nl_count))
            i = j
            continue

        # Normal string "..."
        if ch == '"':
            j = i + 1
            nl_count = 0
            has_escape = False
            content_end = j
            while j < n:
                if src[j] == "\\":
                    has_escape = True
                    if j + 1 < n and src[j + 1] == "\n":
                        nl_count += 1
                    j += 2
                    continue
                if src[j] == '"':
                    content_end = j
                    j += 1
                    break
                if src[j] == "\n":
                    nl_count += 1
                j += 1
            else:
                content_end = j
            lit_val = src[i + 1 : content_end] if (not has_escape and nl_count == 0) else ""
            if (
                lit_val in _KNOWN_TARGET_OS
                and re.search(r"#\s*!?\s*\[\s*cfg\s*\([^]]*\btarget_os\s*=\s*$", "".join(out[-256:]))
            ):
                out.append(f'"{lit_val}"')
            else:
                out.append('""' + ("\n" * nl_count))
            i = j
            continue

        # Char / byte literal (avoid confusing lifetimes like 'a or 'static)
        if (ch == "b" and i + 1 < n and src[i + 1] == "'" and (i == 0 or not _is_rust_ident_char(src[i - 1]))) or ch == "'":
            m = _CHAR_LIT_RE.match(src, i)
            if m is not None:
                out.append("' '")
                i = m.end()
                continue

        out.append(ch)
        i += 1

    return "".join(out)


def _find_matching_delim(code: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    i = open_idx
    n = len(code)
    while i < n:
        if code[i] == open_ch:
            depth += 1
        elif code[i] == close_ch:
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return n


_CFG_TOKEN_RE = re.compile(r'\s*(?:([A-Za-z_][A-Za-z0-9_]*)|"([^"]*)"|([(),=]))')


def _parse_cfg_predicate(attr_body: str) -> Any | None:
    m = re.match(r"^\s*cfg\s*\((.*)\)\s*$", attr_body, re.DOTALL)
    if not m:
        return None
    src = m.group(1)
    tokens: list[tuple[str, str]] = []
    pos = 0
    while pos < len(src):
        if src[pos:].strip() == "":
            break
        tm = _CFG_TOKEN_RE.match(src, pos)
        if not tm:
            return None
        if tm.group(1) is not None:
            tokens.append(("IDENT", tm.group(1)))
        elif tm.group(2) is not None:
            tokens.append(("STR", tm.group(2)))
        else:
            tokens.append(("SYM", tm.group(3)))
        pos = tm.end()
    if not tokens:
        return None
    idx = 0

    def _parse_expr() -> Any | None:
        nonlocal idx
        if idx >= len(tokens) or tokens[idx][0] != "IDENT":
            return None
        name = tokens[idx][1]
        idx += 1
        if idx < len(tokens) and tokens[idx] == ("SYM", "("):
            idx += 1
            args: list[Any] = []
            while idx < len(tokens) and tokens[idx] != ("SYM", ")"):
                arg = _parse_expr()
                if arg is None:
                    return None
                args.append(arg)
                if idx < len(tokens) and tokens[idx] == ("SYM", ","):
                    idx += 1
                elif idx < len(tokens) and tokens[idx] != ("SYM", ")"):
                    return None
            if idx >= len(tokens) or tokens[idx] != ("SYM", ")"):
                return None
            idx += 1
            if name == "not":
                if len(args) != 1:
                    return None
                return ("not", args)
            if name in ("all", "any"):
                return (name, args)
            return None
        if idx < len(tokens) and tokens[idx] == ("SYM", "="):
            idx += 1
            if idx >= len(tokens) or tokens[idx][0] not in ("STR", "IDENT"):
                return None
            val = tokens[idx][1]
            idx += 1
            return ("kv", name, val)
        return ("flag", name)

    node = _parse_expr()
    if node is None or idx != len(tokens):
        return None
    return node


def _uniquify_empty_kvs(node: Any, counter: list[int]) -> Any:
    kind = node[0]
    if kind in ("all", "any"):
        return (kind, [_uniquify_empty_kvs(c, counter) for c in node[1]])
    if kind == "not":
        return ("not", [_uniquify_empty_kvs(node[1][0], counter)])
    if kind == "kv" and node[2] == "":
        cid = counter[0]
        counter[0] += 1
        return ("kv", f"{node[1]}#{cid}", "")
    return node


def _collect_cfg_atoms(node: Any, out: set[Any] | None = None) -> set[Any]:
    atoms = out if out is not None else set()
    kind = node[0]
    if kind in ("all", "any"):
        for c in node[1]:
            _collect_cfg_atoms(c, atoms)
    elif kind == "not":
        _collect_cfg_atoms(node[1][0], atoms)
    else:
        atoms.add(node)
    return atoms


def _eval_cfg(node: Any, env: Mapping[Any, bool]) -> bool:
    kind = node[0]
    if kind == "all":
        return all(_eval_cfg(c, env) for c in node[1])
    if kind == "any":
        return any(_eval_cfg(c, env) for c in node[1])
    if kind == "not":
        return not _eval_cfg(node[1][0], env)
    return bool(env.get(node, False))


def _is_positive_cfg_test(attr_body: str) -> bool:
    node = _parse_cfg_predicate(attr_body)
    if node is None:
        return False
    # Give stripped empty-string kv values distinct identities so two distinct
    # feature = "..." checks cannot collide as a fake contradiction.
    node = _uniquify_empty_kvs(node, [0])
    atoms = _collect_cfg_atoms(node)
    test_atom = ("flag", "test")
    if test_atom not in atoms:
        return False
    other_atoms = sorted(atoms - {test_atom})
    if len(other_atoms) > 8:
        return False
    for vals in itertools.product((False, True), repeat=len(other_atoms)):
        env: dict[Any, bool] = dict(zip(other_atoms, vals))
        env[test_atom] = False
        if _eval_cfg(node, env):
            return False
    return True


def _is_cfg_target_os(attr_body: str) -> bool:
    node = _parse_cfg_predicate(attr_body)
    if node is None:
        return False
    atoms = _collect_cfg_atoms(node)
    has_known_os = any(
        a[0] == "kv" and a[1] == "target_os" and a[2] in _KNOWN_TARGET_OS
        for a in atoms
    )
    if not has_known_os:
        return False
    other_atoms = sorted(a for a in atoms if not (a[0] == "kv" and a[1] == "target_os"))
    if len(other_atoms) > 8:
        return False
    for os_val in _KNOWN_TARGET_OS:
        always_false = True
        for vals in itertools.product((False, True), repeat=len(other_atoms)):
            env: dict[Any, bool] = dict(zip(other_atoms, vals))
            for a in atoms:
                if a[0] == "kv" and a[1] == "target_os":
                    env[a] = (a[2] == os_val)
            if _eval_cfg(node, env):
                always_false = False
                break
        if always_false:
            return True
    return False


def _scan_rust_item_end(code: str, start_idx: int) -> int:
    """Starting after one or more attributes, scan forward to the end of the Rust item."""
    n = len(code)
    j = start_idx
    while j < n:
        while j < n and code[j].isspace():
            j += 1
        if j < n and code[j] == "#" and j + 1 < n and code[j + 1] == "[":
            j = _find_matching_delim(code, j + 1, "[", "]")
            continue
        break

    paren_depth = 0
    bracket_depth = 0
    while j < n:
        ch = code[j]
        if ch == "(":
            paren_depth += 1
        elif ch == ")" and paren_depth > 0:
            paren_depth -= 1
        elif ch == "[":
            bracket_depth += 1
        elif ch == "]" and bracket_depth > 0:
            bracket_depth -= 1
        elif ch == ";" and paren_depth == 0 and bracket_depth == 0:
            return j + 1
        elif ch == "{" and paren_depth == 0 and bracket_depth == 0:
            end_brace = _find_matching_delim(code, j, "{", "}")
            k = end_brace
            while k < n and code[k].isspace():
                k += 1
            if k < n and code[k] == ";":
                return k + 1
            if re.match(r"else\b", code[k:]):
                j = k + 4
                continue
            return end_brace
        j += 1
    return n


def _inline_mod_name_before_brace(code: str, brace_idx: int) -> str | None:
    head = code[max(0, brace_idx - 128) : brace_idx]
    m = re.search(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*$", head)
    return m.group(1) if m else None


def _qualify_mod_name(block_stack: list[str | None], mod_name: str) -> str:
    prefix_parts = [m for m in block_stack if m is not None]
    if prefix_parts:
        return "/".join(prefix_parts + [mod_name])
    return mod_name


def strip_rust_cfg_test_blocks(stripped_code: str) -> tuple[str, set[str], bool]:
    """Strip #[cfg(test)] items from comment/string-stripped Rust code.

    Returns (cleaned_code, gated_test_mod_names, whole_file_is_cfg_test).
    """
    n = len(stripped_code)
    chars = list(stripped_code)
    gated_mods: set[str] = set()
    whole_file_test = False
    block_stack: list[str | None] = []
    i = 0
    while i < n:
        ch = stripped_code[i]
        if ch == "{":
            block_stack.append(_inline_mod_name_before_brace(stripped_code, i))
            i += 1
            continue
        if ch == "}":
            if block_stack:
                block_stack.pop()
            i += 1
            continue

        if ch == "#":
            m_inner = re.match(r"#\s*!\s*\[", stripped_code[i:])
            if m_inner:
                open_b = i + m_inner.end() - 1
                end_b = _find_matching_delim(stripped_code, open_b, "[", "]")
                body = stripped_code[open_b + 1 : end_b - 1]
                if _is_positive_cfg_test(body) and not block_stack:
                    whole_file_test = True
                i = end_b
                continue

            m_outer = re.match(r"#\s*\[", stripped_code[i:])
            if m_outer:
                attr_group_start = i
                has_cfg_test = False
                after_attrs = i
                while after_attrs < n:
                    ws_m = re.match(r"\s*#\s*\[", stripped_code[after_attrs:])
                    if not ws_m:
                        break
                    nb = after_attrs + ws_m.end() - 1
                    end_b = _find_matching_delim(stripped_code, nb, "[", "]")
                    body = stripped_code[nb + 1 : end_b - 1]
                    if _is_positive_cfg_test(body):
                        has_cfg_test = True
                    after_attrs = end_b
                if has_cfg_test:
                    mod_decl = re.match(
                        r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;",
                        stripped_code[after_attrs:],
                    )
                    if mod_decl:
                        gated_mods.add(_qualify_mod_name(block_stack, mod_decl.group(1)))
                    item_end = _scan_rust_item_end(stripped_code, after_attrs)
                    for idx in range(attr_group_start, item_end):
                        if chars[idx] != "\n":
                            chars[idx] = " "
                    i = item_end
                    continue
                i = after_attrs
                continue
        i += 1
    return "".join(chars), gated_mods, whole_file_test


def find_ungated_unsafe_and_extern(
    stripped_code: str,
    file_already_gated: bool = False,
) -> tuple[list[tuple[int, str]], set[str]]:
    """Inspect comment/string/cfg(test)-stripped Rust code for ungated unsafe or extern ABI.

    Returns (list of (line_no, snippet), set of `#[cfg(... target_os ...)] mod <name>;` names).
    """
    n = len(stripped_code)
    gated_spans: list[tuple[int, int]] = []
    gated_submods: set[str] = set()
    block_stack: list[tuple[int, str | None]] = []
    whole_file_gated = file_already_gated

    i = 0
    while i < n:
        ch = stripped_code[i]
        if ch == "{":
            block_stack.append((i, _inline_mod_name_before_brace(stripped_code, i)))
            i += 1
            continue
        if ch == "}":
            if block_stack:
                block_stack.pop()
            i += 1
            continue
        if ch == "#":
            m_inner = re.match(r"#\s*!\s*\[", stripped_code[i:])
            if m_inner:
                open_b = i + m_inner.end() - 1
                end_b = _find_matching_delim(stripped_code, open_b, "[", "]")
                body = stripped_code[open_b + 1 : end_b - 1]
                if _is_cfg_target_os(body):
                    if not block_stack:
                        whole_file_gated = True
                    else:
                        block_open = block_stack[-1][0]
                        block_end = _find_matching_delim(stripped_code, block_open, "{", "}")
                        gated_spans.append((block_open, block_end))
                i = end_b
                continue

            m_outer = re.match(r"#\s*\[", stripped_code[i:])
            if m_outer:
                open_b = i + m_outer.end() - 1
                end_b = _find_matching_delim(stripped_code, open_b, "[", "]")
                body = stripped_code[open_b + 1 : end_b - 1]
                if _is_cfg_target_os(body):
                    after_attrs = end_b
                    while after_attrs < n:
                        ws_m = re.match(r"\s*#\s*\[", stripped_code[after_attrs:])
                        if ws_m:
                            nb = after_attrs + ws_m.end() - 1
                            after_attrs = _find_matching_delim(stripped_code, nb, "[", "]")
                        else:
                            break
                    mod_decl = re.match(
                        r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;",
                        stripped_code[after_attrs:],
                    )
                    if mod_decl:
                        mod_stack = [m for _, m in block_stack]
                        gated_submods.add(_qualify_mod_name(mod_stack, mod_decl.group(1)))
                    item_end = _scan_rust_item_end(stripped_code, after_attrs)
                    gated_spans.append((i, item_end))
                    i = end_b
                    continue
                i = end_b
                continue
        i += 1

    if whole_file_gated:
        return [], gated_submods

    def _in_gated(pos: int) -> bool:
        return any(start <= pos < end for start, end in gated_spans)

    findings: list[tuple[int, str]] = []
    seen_positions: set[int] = set()
    for pattern in (r"\bunsafe\b", r'\bextern\s*""'):
        for m in re.finditer(pattern, stripped_code):
            pos = m.start()
            if pos in seen_positions:
                continue
            if not _in_gated(pos):
                seen_positions.add(pos)
                line_no = stripped_code.count("\n", 0, pos) + 1
                line_start = stripped_code.rfind("\n", 0, pos) + 1
                line_end = stripped_code.find("\n", pos)
                if line_end == -1:
                    line_end = n
                snippet = stripped_code[line_start:line_end].strip()
                findings.append((line_no, snippet))
    findings.sort(key=lambda item: item[0])
    return findings, gated_submods


def collect_crate_src_files(src_dir: Path) -> list[Path]:
    return sorted(src_dir.rglob("*.rs"))


def module_prefix_for_file(rel_parts: tuple[str, ...]) -> str:
    """Return the Rust module path prefix declared by a source file inside src/."""
    if not rel_parts:
        return ""
    parts = list(rel_parts)
    if parts[-1] in ("lib.rs", "main.rs", "mod.rs"):
        parts.pop()
    elif parts[-1].endswith(".rs"):
        parts[-1] = parts[-1][:-3]
    return "/".join(parts)


def is_module_gated_by_parent(rel_parts: tuple[str, ...], gated_mods: set[str]) -> bool:
    """Check whether a relative path inside src/ falls under a path-qualified gated mod."""
    if not rel_parts or not gated_mods:
        return False
    if len(rel_parts) == 1 and rel_parts[0] in ("lib.rs", "main.rs"):
        return False
    parts = list(rel_parts)
    if parts[-1].endswith(".rs"):
        parts[-1] = parts[-1][:-3]
    if parts[-1] == "mod":
        parts.pop()
    if not parts:
        return False
    mod_path = "/".join(parts)
    return any(mod_path == gm or mod_path.startswith(f"{gm}/") for gm in gated_mods)


# ---------------------------------------------------------------------------
# Nix Lexer & Structural Extractor
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class NixToken:
    kind: Literal["IDENT", "STR", "SYM", "NUM", "PATH"]
    value: str
    line: int
    col: int


class NixSyntaxError(Exception):
    pass


def lex_nix(text: str) -> list[NixToken]:
    """Lex Nix source handling comments, strings, indented strings, and ${...} antiquotations."""
    tokens: list[NixToken] = []
    n = len(text)
    i = 0
    line = 1
    line_start = 0

    # Stack items: (delim, open_line, open_col, resume_str_mode)
    # resume_str_mode is None for normal brackets or '"' / "''" for "${".
    stack: list[tuple[str, int, int, str | None]] = []
    str_mode: str | None = None
    str_open_line = 1
    str_open_col = 1

    def _col(pos: int) -> int:
        return pos - line_start + 1

    def _advance(count: int) -> None:
        nonlocal i, line, line_start
        for _ in range(count):
            if i < n and text[i] == "\n":
                line += 1
                line_start = i + 1
            i += 1

    str_buf: list[str] = []

    while i < n or str_mode is not None:
        if str_mode == '"':
            if i >= n:
                raise NixSyntaxError(f'Unclosed "..." string opened at {str_open_line}:{str_open_col}')
            if text[i] == '"':
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                str_mode = None
                _advance(1)
                continue
            if text[i] == "\\":
                if i + 1 >= n:
                    raise NixSyntaxError(f'Trailing backslash in "..." string at {line}:{_col(i)}')
                esc = text[i + 1]
                mapping = {"n": "\n", "r": "\r", "t": "\t", '"': '"', "\\": "\\", "$": "$"}
                str_buf.append(mapping.get(esc, esc))
                _advance(2)
                continue
            if text[i : i + 2] == "${":
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                stack.append(("${", line, _col(i), '"'))
                tokens.append(NixToken("SYM", "${", line, _col(i)))
                str_mode = None
                _advance(2)
                continue
            str_buf.append(text[i])
            _advance(1)
            continue

        if str_mode == "''":
            if i >= n:
                raise NixSyntaxError(f"Unclosed ''...'' string opened at {str_open_line}:{str_open_col}")
            if text.startswith("'''", i):
                str_buf.append("''")
                _advance(3)
                continue
            if text.startswith("''$", i):
                str_buf.append("$")
                _advance(3)
                continue
            if text.startswith("''\\", i):
                if i + 4 > n:
                    raise NixSyntaxError(f"Incomplete ''\\ escape in indented string at {line}:{_col(i)}")
                esc = text[i + 3]
                mapping = {"n": "\n", "r": "\r", "t": "\t"}
                str_buf.append(mapping.get(esc, esc))
                _advance(4)
                continue
            if text[i : i + 2] == "${":
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                stack.append(("${", line, _col(i), "''"))
                tokens.append(NixToken("SYM", "${", line, _col(i)))
                str_mode = None
                _advance(2)
                continue
            if text.startswith("''", i):
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                str_mode = None
                _advance(2)
                continue
            str_buf.append(text[i])
            _advance(1)
            continue

        # Normal Nix lexing mode
        if i >= n:
            break
        ch = text[i]
        if ch.isspace():
            _advance(1)
            continue

        # Line comment
        if ch == "#":
            while i < n and text[i] != "\n":
                _advance(1)
            continue

        # Block comment (non-nested in Nix)
        if text[i : i + 2] == "/*":
            open_l, open_c = line, _col(i)
            _advance(2)
            closed = False
            while i < n:
                if text[i : i + 2] == "*/":
                    _advance(2)
                    closed = True
                    break
                _advance(1)
            if not closed:
                raise NixSyntaxError(f"Unclosed /* ... */ block comment opened at {open_l}:{open_c}")
            continue

        # Double-quoted string
        if ch == '"':
            str_mode = '"'
            str_open_line = line
            str_open_col = _col(i)
            str_buf.clear()
            _advance(1)
            continue

        # Indented string ''...''
        if text[i : i + 2] == "''":
            str_mode = "''"
            str_open_line = line
            str_open_col = _col(i)
            str_buf.clear()
            _advance(2)
            continue

        # Opening delimiters
        if ch in "{[(":
            stack.append((ch, line, _col(i), None))
            tokens.append(NixToken("SYM", ch, line, _col(i)))
            _advance(1)
            continue

        # Closing delimiters
        if ch in "}])":
            if not stack:
                raise NixSyntaxError(f"Unmatched closing '{ch}' at {line}:{_col(i)}")
            top_delim, open_l, open_c, resume = stack.pop()
            expected = {"{": "}", "[": "]", "(": ")", "${": "}"}[top_delim]
            if ch != expected:
                raise NixSyntaxError(
                    f"Mismatched delimiter '{ch}' at {line}:{_col(i)} (expected '{expected}' for '{top_delim}' opened at {open_l}:{open_c})"
                )
            tokens.append(NixToken("SYM", ch, line, _col(i)))
            _advance(1)
            if resume is not None:
                str_mode = resume
                str_open_line = line
                str_open_col = _col(i)
                str_buf.clear()
            continue

        # Ellipsis ...
        if text[i : i + 3] == "...":
            tokens.append(NixToken("SYM", "...", line, _col(i)))
            _advance(3)
            continue

        # Two-char symbols
        if text[i : i + 2] in ("++", "==", "!=", "<=", ">=", "&&", "||", "//", "->"):
            tokens.append(NixToken("SYM", text[i : i + 2], line, _col(i)))
            _advance(2)
            continue

        # Path literal (e.g. ./foo, ../foo, /foo/bar, ~/foo)
        path_m = re.match(r"(?:~|\.{1,2})?(?:/[A-Za-z0-9._+-]+)+/?", text[i:])
        if path_m and (i == 0 or text[i - 1].isspace() or text[i - 1] in "(=[:,;{"):
            val = path_m.group(0)
            tokens.append(NixToken("PATH", val, line, _col(i)))
            _advance(len(val))
            continue

        # Number
        num_m = re.match(r"[0-9]+(?:\.[0-9]+)?", text[i:])
        if num_m:
            val = num_m.group(0)
            tokens.append(NixToken("NUM", val, line, _col(i)))
            _advance(len(val))
            continue

        # Identifier
        ident_m = re.match(r"[A-Za-z_][A-Za-z0-9_'-]*", text[i:])
        if ident_m:
            val = ident_m.group(0)
            tokens.append(NixToken("IDENT", val, line, _col(i)))
            _advance(len(val))
            continue

        # Single-char operators/punctuation
        if ch in "=;:.,@?+-*/<>!":
            tokens.append(NixToken("SYM", ch, line, _col(i)))
            _advance(1)
            continue

        raise NixSyntaxError(f"Unexpected character {ch!r} at {line}:{_col(i)}")

    if stack:
        top_delim, open_l, open_c, _ = stack[-1]
        raise NixSyntaxError(f"Unclosed delimiter '{top_delim}' opened at {open_l}:{open_c}")
    return tokens


@dataclass
class NixExprSummary:
    tokens: list[NixToken]
    let_bindings: dict[str, list[NixToken]]
    top_attrs: dict[tuple[str, ...], list[NixToken]]
    duplicate_keys: list[str]
    has_lambda_header: bool
    has_top_attrset: bool


def _match_bracket(tokens: list[NixToken], idx: int, open_sym: str, close_sym: str) -> int:
    depth = 0
    i = idx
    n = len(tokens)
    while i < n:
        tok = tokens[i]
        if tok.kind == "SYM" and tok.value == open_sym:
            depth += 1
        elif tok.kind == "SYM" and tok.value == close_sym:
            depth -= 1
            if depth == 0:
                return i + 1
        elif tok.kind == "SYM" and tok.value == "${":
            depth += 1
        elif tok.kind == "SYM" and tok.value == "}" and open_sym == "${":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return n


def _unwrap_rhs_attrset(
    expr_tokens: list[NixToken],
    duplicate_keys: list[str],
) -> tuple[int, int, dict[str, list[NixToken]]] | None:
    """If expr_tokens is an attrset (optionally wrapped in rec / let..in / with..;), return (open_idx, end_idx, local_lets)."""
    k = 0
    n_expr = len(expr_tokens)
    local_lets: dict[str, list[NixToken]] = {}
    while k < n_expr:
        tk = expr_tokens[k]
        if tk.kind == "IDENT" and tk.value == "rec":
            k += 1
            continue
        if tk.kind == "IDENT" and tk.value == "let":
            local_flat: dict[tuple[str, ...], list[NixToken]] = {}
            next_k = _parse_attr_bindings(
                expr_tokens, k + 1, n_expr, (), local_flat, duplicate_keys, stop_on_in=True
            )
            if next_k <= k + 1 or expr_tokens[next_k - 1].value != "in":
                raise NixSyntaxError(f"Missing 'in' for 'let' expression at line {tk.line}")
            for lp, lv in local_flat.items():
                if len(lp) == 1:
                    local_lets[lp[0]] = lv
            k = next_k
            continue
        if tk.kind == "IDENT" and tk.value == "with":
            d = 0
            m = k + 1
            found_semi = False
            while m < n_expr:
                mt = expr_tokens[m]
                if mt.kind == "SYM" and mt.value in ("{", "[", "(", "${"):
                    d += 1
                elif mt.kind == "SYM" and mt.value in ("}", "]", ")"):
                    d -= 1
                elif mt.kind == "SYM" and mt.value == ";" and d == 0:
                    found_semi = True
                    m += 1
                    break
                m += 1
            if not found_semi:
                return None
            k = m
            continue
        break
    if k < n_expr and expr_tokens[k].kind == "SYM" and expr_tokens[k].value == "{":
        end_b = _match_bracket(expr_tokens, k, "{", "}")
        if end_b == n_expr or (
            end_b < n_expr
            and expr_tokens[end_b].kind == "SYM"
            and expr_tokens[end_b].value == "//"
        ):
            return (k, end_b, local_lets)
    return None


def _parse_attr_bindings(
    tokens: list[NixToken],
    start: int,
    end: int,
    prefix: tuple[str, ...],
    out_map: dict[tuple[str, ...], list[NixToken]],
    duplicate_keys: list[str],
    stop_on_in: bool = False,
    seen_paths: set[tuple[str, ...]] | None = None,
) -> int:
    """Parse `a.b = expr;` bindings inside `{ ... }` or `let ... in` and detect duplicates."""
    shared_seen = seen_paths if seen_paths is not None else set()
    i = start
    while i < end:
        tok = tokens[i]
        if stop_on_in and tok.kind == "IDENT" and tok.value == "in":
            return i + 1
        if tok.kind == "IDENT" and tok.value == "inherit":
            # Scan inherit [(src)] attr1 attr2 ... ;
            j = i + 1
            while j < end and not (tokens[j].kind == "SYM" and tokens[j].value == ";"):
                if tokens[j].kind == "SYM" and tokens[j].value == "(":
                    j = _match_bracket(tokens, j, "(", ")")
                    continue
                if tokens[j].kind in ("IDENT", "STR"):
                    path = prefix + (tokens[j].value,)
                    if path in shared_seen:
                        duplicate_keys.append(".".join(path))
                    shared_seen.add(path)
                    out_map[path] = [tokens[j]]
                j += 1
            if j >= end or tokens[j].value != ";":
                raise NixSyntaxError(f"Missing ';' after inherit at line {tok.line}")
            i = j + 1
            continue

        # Parse dotted attrpath up to '='
        key_parts: list[str] = []
        j = i
        while j < end:
            cur = tokens[j]
            if cur.kind in ("IDENT", "STR"):
                key_parts.append(cur.value)
                j += 1
                if j < end and tokens[j].kind == "SYM" and tokens[j].value == ".":
                    j += 1
                    continue
                break
            raise NixSyntaxError(
                f"Expected attribute name at {cur.line}:{cur.col}, found {cur.value!r}"
            )
        if not key_parts or j >= end or not (tokens[j].kind == "SYM" and tokens[j].value == "="):
            raise NixSyntaxError(f"Expected '=' after attribute {'.'.join(key_parts)!r} at line {tok.line}")
        j += 1  # consume '='

        # Scan RHS expression until ';' at depth 0 (skipping ';' belonging to `with`, `assert`, or nested `let ... in`)
        expr_start = j
        depth = 0
        let_depth = 0
        expr_semi_depth = 0
        while j < end:
            t = tokens[j]
            prev_is_dot = j > expr_start and tokens[j - 1].kind == "SYM" and tokens[j - 1].value == "."
            next_is_attr_or_eq = (
                j + 1 < end and tokens[j + 1].kind == "SYM" and tokens[j + 1].value in (".", "=")
            )
            if t.kind == "SYM" and t.value in ("{", "[", "(", "${"):
                depth += 1
            elif t.kind == "SYM" and t.value in ("}", "]", ")"):
                depth -= 1
                if depth < 0:
                    raise NixSyntaxError(f"Unexpected '{t.value}' in binding at {t.line}:{t.col}")
            elif t.kind == "SYM" and t.value == "=" and depth == 0 and let_depth == 0:
                raise NixSyntaxError(
                    f"Unexpected '=' in binding {'.'.join(key_parts)!r} at {t.line}:{t.col} (missing ';')"
                )
            elif depth == 0 and t.kind == "IDENT" and not prev_is_dot and not next_is_attr_or_eq:
                if t.value == "let":
                    let_depth += 1
                elif t.value == "in" and let_depth > 0:
                    let_depth -= 1
                elif t.value in ("with", "assert") and let_depth == 0:
                    expr_semi_depth += 1
            elif t.kind == "SYM" and t.value == ";" and depth == 0:
                if let_depth > 0:
                    pass
                elif expr_semi_depth > 0:
                    expr_semi_depth -= 1
                else:
                    break
            j += 1
        if j >= end or not (tokens[j].kind == "SYM" and tokens[j].value == ";"):
            raise NixSyntaxError(f"Missing ';' for binding {'.'.join(key_parts)} opened at line {tok.line}")

        expr_tokens = tokens[expr_start:j]
        if not expr_tokens:
            raise NixSyntaxError(f"Empty expression for binding {'.'.join(key_parts)!r} at line {tok.line}")
        full_path = prefix + tuple(key_parts)
        if full_path in shared_seen:
            duplicate_keys.append(".".join(full_path))
        shared_seen.add(full_path)
        out_map[full_path] = expr_tokens

        # If RHS is an attrset (optionally wrapped in rec / let..in / with..; or merged with //),
        # recurse using the shared seen_paths set to index nested attrs and catch split duplicates.
        unwrapped = _unwrap_rhs_attrset(expr_tokens, duplicate_keys)
        if unwrapped is not None:
            open_idx, end_idx, local_lets = unwrapped
            before_refs = {k: v for k, v in out_map.items() if k != full_path} if local_lets else {}
            _parse_attr_bindings(
                expr_tokens,
                open_idx + 1,
                end_idx - 1,
                full_path,
                out_map,
                duplicate_keys,
                stop_on_in=False,
                seen_paths=shared_seen,
            )
            if local_lets:
                for kpath in list(out_map.keys()):
                    if len(kpath) > len(full_path) and kpath[: len(full_path)] == full_path:
                        if out_map[kpath] is not before_refs.get(kpath):
                            out_map[kpath] = expand_nix_expr_tokens(out_map[kpath], local_lets)
            if end_idx < len(expr_tokens):
                _scan_nested_attrsets_for_dups(expr_tokens[end_idx:], duplicate_keys)
        else:
            # Also scan any nested `{ ... }` attrsets inside expressions
            _scan_nested_attrsets_for_dups(expr_tokens, duplicate_keys)

        i = j + 1
    return i


def _scan_nested_attrsets_for_dups(expr_tokens: list[NixToken], duplicate_keys: list[str]) -> None:
    i = 0
    n = len(expr_tokens)
    while i < n:
        if expr_tokens[i].kind == "SYM" and expr_tokens[i].value == "{":
            end_b = _match_bracket(expr_tokens, i, "{", "}")
            # Distinguish attrset `{ a = 1; }` from lambda `{ a, ... }:`
            if not (end_b < n and expr_tokens[end_b].kind == "SYM" and expr_tokens[end_b].value == ":"):
                # Only treat as attrset if it contains '=' at depth 0 inside it
                has_eq = False
                d = 0
                for k in range(i + 1, end_b - 1):
                    tk = expr_tokens[k]
                    if tk.kind == "SYM" and tk.value in ("{", "[", "(", "${"):
                        d += 1
                    elif tk.kind == "SYM" and tk.value in ("}", "]", ")"):
                        d -= 1
                    elif tk.kind == "SYM" and tk.value == "=" and d == 0:
                        has_eq = True
                        break
                if has_eq:
                    sub_map: dict[tuple[str, ...], list[NixToken]] = {}
                    _parse_attr_bindings(expr_tokens, i + 1, end_b - 1, (), sub_map, duplicate_keys)
            i = end_b
            continue
        i += 1


def parse_nix_file(text: str) -> NixExprSummary:
    tokens = lex_nix(text)
    if not tokens:
        raise NixSyntaxError("Empty Nix file")

    n = len(tokens)
    i = 0
    has_lambda = False

    # Check optional lambda header: `{ ... }:` or `arg @ { ... }:` or `{ ... } @ arg:` or `pkgs:`
    if tokens[i].kind == "SYM" and tokens[i].value == "{":
        end_hdr = _match_bracket(tokens, i, "{", "}")
        j = end_hdr
        if j + 1 < n and tokens[j].kind == "SYM" and tokens[j].value == "@" and tokens[j + 1].kind == "IDENT":
            j += 2
        if j < n and tokens[j].kind == "SYM" and tokens[j].value == ":":
            has_lambda = True
            i = j + 1
    elif tokens[i].kind == "IDENT":
        if i + 1 < n and tokens[i + 1].kind == "SYM" and tokens[i + 1].value == ":":
            has_lambda = True
            i += 2
        elif (
            i + 2 < n
            and tokens[i + 1].kind == "SYM"
            and tokens[i + 1].value == "@"
            and tokens[i + 2].kind == "SYM"
            and tokens[i + 2].value == "{"
        ):
            end_hdr = _match_bracket(tokens, i + 2, "{", "}")
            if end_hdr < n and tokens[end_hdr].kind == "SYM" and tokens[end_hdr].value == ":":
                has_lambda = True
                i = end_hdr + 1

    let_bindings: dict[str, list[NixToken]] = {}
    duplicate_keys: list[str] = []

    if i < n and tokens[i].kind == "IDENT" and tokens[i].value == "let":
        let_flat: dict[tuple[str, ...], list[NixToken]] = {}
        next_i = _parse_attr_bindings(tokens, i + 1, n, (), let_flat, duplicate_keys, stop_on_in=True)
        # Verify 'in' was actually consumed
        if next_i <= i + 1 or tokens[next_i - 1].value != "in":
            raise NixSyntaxError("Missing 'in' for 'let' expression")
        for kpath, vtoks in let_flat.items():
            if len(kpath) == 1:
                let_bindings[kpath[0]] = vtoks
        i = next_i

    top_attrs: dict[tuple[str, ...], list[NixToken]] = {}
    has_top_attrset = False
    if i < n and tokens[i].kind == "SYM" and tokens[i].value == "{":
        end_top = _match_bracket(tokens, i, "{", "}")
        if end_top != n:
            raise NixSyntaxError(f"Unexpected trailing tokens after top-level attrset at line {tokens[end_top].line}")
        has_top_attrset = True
        _parse_attr_bindings(tokens, i + 1, end_top - 1, (), top_attrs, duplicate_keys)
    else:
        raise NixSyntaxError("Expected top-level Nix attribute set '{ ... }'")

    return NixExprSummary(
        tokens=tokens,
        let_bindings=let_bindings,
        top_attrs=top_attrs,
        duplicate_keys=duplicate_keys,
        has_lambda_header=has_lambda,
        has_top_attrset=has_top_attrset,
    )


def _is_nix_attr_path_tokens(toks: list[NixToken]) -> bool:
    if not toks or len(toks) % 2 == 0:
        return False
    for idx, tok in enumerate(toks):
        if idx % 2 == 0:
            if tok.kind != "IDENT":
                return False
        else:
            if not (tok.kind == "SYM" and tok.value == "."):
                return False
    return True


def expand_nix_expr_tokens(
    expr_tokens: list[NixToken],
    let_bindings: dict[str, list[NixToken]],
    seen_vars: set[str] | None = None,
) -> list[NixToken]:
    """Expand `let` variable references (including dotted attrset prefixes) inside a Nix expression."""
    visited = set(seen_vars) if seen_vars else set()
    expanded: list[NixToken] = []
    n = len(expr_tokens)
    i = 0
    while i < n:
        tok = expr_tokens[i]
        prev_is_dot = i > 0 and expr_tokens[i - 1].kind == "SYM" and expr_tokens[i - 1].value == "."
        next_is_dot = i + 1 < n and expr_tokens[i + 1].kind == "SYM" and expr_tokens[i + 1].value == "."
        if (
            tok.kind == "IDENT"
            and not prev_is_dot
            and tok.value in let_bindings
            and tok.value not in visited
        ):
            rhs = let_bindings[tok.value]
            if not next_is_dot or _is_nix_attr_path_tokens(rhs):
                expanded.extend(expand_nix_expr_tokens(rhs, let_bindings, visited | {tok.value}))
                i += 1
                continue
        expanded.append(tok)
        i += 1
    return expanded


def extract_nix_list_items(
    expr_tokens: list[NixToken],
    let_bindings: dict[str, list[NixToken]],
    include_strings: bool = True,
) -> list[str]:
    """Collect dotted attribute names (and optionally string values) from Nix list expressions."""
    expanded = expand_nix_expr_tokens(expr_tokens, let_bindings)
    items: list[str] = []
    n = len(expanded)
    i = 0
    while i < n:
        tok = expanded[i]
        if tok.kind == "STR":
            if include_strings:
                items.append(tok.value)
            i += 1
            continue
        if tok.kind == "IDENT":
            parts = [tok.value]
            j = i + 1
            while (
                j + 1 < n
                and expanded[j].kind == "SYM"
                and expanded[j].value == "."
                and expanded[j + 1].kind in ("IDENT", "STR")
            ):
                parts.append(expanded[j + 1].value)
                j += 2
            items.append(".".join(parts))
            i = j
            continue
        i += 1
    return items


def extract_nix_string_text(
    expr_tokens: list[NixToken],
    let_bindings: dict[str, list[NixToken]],
    strip_comments: bool = False,
) -> str:
    """Reconstruct readable text from string literals and antiquotations in a Nix binding."""
    expanded = expand_nix_expr_tokens(expr_tokens, let_bindings)
    if not strip_comments:
        parts: list[str] = []
        for tok in expanded:
            if tok.kind in ("STR", "IDENT", "PATH", "NUM"):
                parts.append(tok.value)
            elif tok.kind == "SYM" and tok.value in (".", "/", "-"):
                parts.append(tok.value)
            else:
                parts.append(" ")
        return " ".join(parts)

    buf: list[str] = []
    interp_depth = 0
    prev_was_word = False
    for tok in expanded:
        if tok.kind == "SYM" and tok.value == "${":
            interp_depth += 1
            prev_was_word = False
            continue
        if tok.kind == "SYM" and tok.value == "}" and interp_depth > 0:
            interp_depth -= 1
            prev_was_word = False
            continue
        if tok.kind == "STR":
            if buf and not buf[-1].endswith((" ", "\n", "\t", '"', "'", "/", ".", "-", "=")):
                buf.append(" ")
            buf.append(tok.value)
            prev_was_word = False
        elif tok.kind in ("IDENT", "PATH", "NUM"):
            if prev_was_word:
                buf.append(" ")
            buf.append(tok.value)
            prev_was_word = True
        elif tok.kind == "SYM" and tok.value in (".", "/", "-"):
            buf.append(tok.value)
            prev_was_word = False
        elif tok.kind == "SYM" and tok.value == "+":
            buf.append(" ")
            prev_was_word = False
        else:
            if buf and not buf[-1].endswith((" ", "\n", "\t")):
                buf.append(" ")
            prev_was_word = False
    return strip_shell_comments("".join(buf))


# ---------------------------------------------------------------------------
# Pure-Python YAML Subset Parser (+ optional ruby -ryaml cross-check)
# ---------------------------------------------------------------------------

class YamlParseError(Exception):
    pass


def _strip_yaml_comment(line: str) -> str:
    in_sq = False
    in_dq = False
    i = 0
    n = len(line)
    while i < n:
        ch = line[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and line[i + 1] == "'":
                i += 2
                continue
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "\\" and in_dq:
            i += 2
            continue
        elif ch == "#" and not in_sq and not in_dq:
            if i == 0 or line[i - 1].isspace():
                return line[:i].rstrip()
        i += 1
    return line


def _has_unclosed_quote_or_bracket(text: str) -> tuple[bool, int]:
    in_sq = False
    in_dq = False
    brackets = 0
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and text[i + 1] == "'":
                i += 2
                continue
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "\\" and in_dq:
            i += 2
            continue
        elif not in_sq and not in_dq:
            if ch in "[{":
                brackets += 1
            elif ch in "]}":
                brackets -= 1
                if brackets < 0:
                    raise YamlParseError(f"Unexpected closing '{ch}' in flow collection")
        i += 1
    return (in_sq or in_dq), brackets


def _split_yaml_mapping_line(text: str, lineno: int) -> tuple[str, str] | None:
    """Split `key: value` outside quotes/brackets. Returns None if not a mapping line."""
    in_sq = False
    in_dq = False
    brackets = 0
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and text[i + 1] == "'":
                i += 2
                continue
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "\\" and in_dq:
            i += 2
            continue
        elif not in_sq and not in_dq:
            if ch in "[{":
                brackets += 1
            elif ch in "]}":
                brackets -= 1
            elif ch == ":" and brackets == 0:
                if i + 1 == n or text[i + 1].isspace():
                    key_raw = text[:i].strip()
                    val_raw = text[i + 1 :].strip()
                    if not key_raw:
                        raise YamlParseError(f"Line {lineno}: empty mapping key")
                    return key_raw, val_raw
        i += 1
    if in_sq or in_dq:
        raise YamlParseError(f"Line {lineno}: unclosed quoted string")
    if brackets != 0:
        raise YamlParseError(f"Line {lineno}: unclosed flow delimiter")
    return None


def _parse_yaml_scalar(raw: str, lineno: int, allow_yaml11_on_bool: bool = False) -> Any:
    s = raw.strip()
    if s == "" or s in ("null", "Null", "NULL", "~"):
        return None
    if s.startswith("'"):
        out_sq: list[str] = []
        i = 1
        closed = False
        while i < len(s):
            if s[i] == "'":
                if i + 1 < len(s) and s[i + 1] == "'":
                    out_sq.append("'")
                    i += 2
                    continue
                if i != len(s) - 1:
                    raise YamlParseError(
                        f"Line {lineno}: unexpected trailing content after single-quoted scalar {s!r}"
                    )
                closed = True
                break
            out_sq.append(s[i])
            i += 1
        if not closed:
            raise YamlParseError(f"Line {lineno}: unclosed quoted scalar {s!r}")
        return "".join(out_sq)
    if s.startswith('"'):
        out_dq: list[str] = []
        i = 1
        closed = False
        while i < len(s):
            if s[i] == "\\" and i + 1 < len(s):
                esc = s[i + 1]
                out_dq.append({"n": "\n", "r": "\r", "t": "\t", "\\": "\\", '"': '"'}.get(esc, esc))
                i += 2
                continue
            if s[i] == '"':
                if i != len(s) - 1:
                    raise YamlParseError(
                        f"Line {lineno}: unexpected trailing content after double-quoted scalar {s!r}"
                    )
                closed = True
                break
            out_dq.append(s[i])
            i += 1
        if not closed:
            raise YamlParseError(f"Line {lineno}: unclosed quoted scalar {s!r}")
        return "".join(out_dq)

    if s.startswith("["):
        return _parse_yaml_flow_list(s, lineno)
    if s.startswith("{"):
        return _parse_yaml_flow_map(s, lineno)

    if s in ("true", "True", "TRUE"):
        return True
    if s in ("false", "False", "FALSE"):
        return False
    if allow_yaml11_on_bool and s in ("on", "On", "ON"):
        return True
    if re.fullmatch(r"-?[0-9]+", s):
        return int(s)
    if re.fullmatch(r"-?[0-9]+\.[0-9]+", s):
        return float(s)
    return s


def _split_flow_items(inner: str, lineno: int) -> list[str]:
    items: list[str] = []
    cur: list[str] = []
    in_sq = False
    in_dq = False
    brackets = 0
    i = 0
    n = len(inner)
    while i < n:
        ch = inner[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and inner[i + 1] == "'":
                cur.append("''")
                i += 2
                continue
            in_sq = not in_sq
            cur.append(ch)
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
            cur.append(ch)
        elif ch == "\\" and in_dq:
            cur.append(inner[i : i + 2])
            i += 2
            continue
        elif not in_sq and not in_dq:
            if ch in "[{":
                brackets += 1
                cur.append(ch)
            elif ch in "]}":
                brackets -= 1
                if brackets < 0:
                    raise YamlParseError(f"Line {lineno}: extra closing '{ch}' in flow collection")
                cur.append(ch)
            elif ch == "," and brackets == 0:
                piece = "".join(cur).strip()
                if not piece:
                    raise YamlParseError(f"Line {lineno}: empty item before ',' in flow collection")
                items.append(piece)
                cur.clear()
            else:
                cur.append(ch)
        else:
            cur.append(ch)
        i += 1
    if in_sq or in_dq or brackets != 0:
        raise YamlParseError(f"Line {lineno}: unclosed flow collection")
    tail = "".join(cur).strip()
    if tail:
        items.append(tail)
    return items


def _parse_yaml_flow_list(s: str, lineno: int) -> list[Any]:
    if not s.endswith("]"):
        raise YamlParseError(f"Line {lineno}: unclosed flow sequence '['")
    inner = s[1:-1].strip()
    if not inner:
        return []
    return [_parse_yaml_scalar(item, lineno) for item in _split_flow_items(inner, lineno)]


def _parse_yaml_flow_map(s: str, lineno: int) -> dict[Any, Any]:
    if not s.endswith("}"):
        raise YamlParseError(f"Line {lineno}: unclosed flow mapping '{{'")
    inner = s[1:-1].strip()
    if not inner:
        return {}
    result: dict[Any, Any] = {}
    for entry in _split_flow_items(inner, lineno):
        kv = _split_yaml_mapping_line(entry, lineno)
        if kv is None:
            raise YamlParseError(f"Line {lineno}: invalid flow map entry {entry!r}")
        k_raw, v_raw = kv
        key = _parse_yaml_scalar(k_raw, lineno, allow_yaml11_on_bool=True)
        result[key] = _parse_yaml_scalar(v_raw, lineno)
    return result


def parse_yaml_subset(text: str) -> Any:
    """Parse YAML subset sufficient for GitHub Actions workflows and devenv.yaml."""
    raw_lines = text.splitlines()
    # Pre-validate no leading tabs on structural lines, collect processed line tuples:
    # We'll work over raw_lines by index so block scalars preserve exact indentation/content.
    n = len(raw_lines)

    def _next_content_idx(idx: int) -> int:
        while idx < n:
            raw = raw_lines[idx]
            indent = len(raw) - len(raw.lstrip(" \t"))
            if "\t" in raw[:indent]:
                raise YamlParseError(f"Line {idx + 1}: tab character in indentation")
            stripped = _strip_yaml_comment(raw).strip()
            if not stripped or stripped in ("---", "..."):
                idx += 1
                continue
            return idx
        return n

    def _line_indent(idx: int) -> int:
        raw = raw_lines[idx]
        lead = len(raw) - len(raw.lstrip(" \t"))
        if "\t" in raw[:lead]:
            raise YamlParseError(f"Line {idx + 1}: tab character in indentation")
        return lead

    def _read_block_scalar(start_idx: int, parent_indent: int, indicator: str) -> tuple[str, int]:
        fold = indicator.startswith(">")
        chomp = "clip"
        if "-" in indicator:
            chomp = "strip"
        elif "+" in indicator:
            chomp = "keep"
        explicit_m = re.search(r"([1-9])", indicator)
        explicit_offset = int(explicit_m.group(1)) if explicit_m else None

        idx = start_idx
        content_lines: list[str] = []
        base_indent: int | None = (parent_indent + explicit_offset) if explicit_offset else None

        while idx < n:
            raw = raw_lines[idx]
            if not raw.strip():
                content_lines.append("")
                idx += 1
                continue
            lead_spaces = len(raw) - len(raw.lstrip(" "))
            if "\t" in raw[:lead_spaces]:
                raise YamlParseError(f"Line {idx + 1}: tab character in indentation")
            if base_indent is None:
                if lead_spaces <= parent_indent:
                    break
                base_indent = lead_spaces
            elif lead_spaces < base_indent:
                break
            content_lines.append(raw[base_indent:] if len(raw) >= base_indent else "")
            idx += 1

        # Trim trailing empty lines according to chomp mode
        if chomp == "strip":
            while content_lines and content_lines[-1] == "":
                content_lines.pop()
            suffix = ""
        elif chomp == "keep":
            suffix = "\n" if content_lines else ""
        else:  # clip
            while content_lines and content_lines[-1] == "":
                content_lines.pop()
            suffix = "\n" if content_lines else ""

        if fold:
            folded: list[str] = []
            for k, ln in enumerate(content_lines):
                if k == 0:
                    folded.append(ln)
                elif ln == "" or content_lines[k - 1] == "":
                    folded.append("\n" + ln)
                else:
                    folded.append(" " + ln)
            return "".join(folded) + suffix, idx
        return "\n".join(content_lines) + suffix, idx

    def _consume_flow_continuation(start_idx: int, initial_val: str) -> tuple[str, int]:
        buf = initial_val
        idx = start_idx
        while True:
            unclosed_q, brackets = _has_unclosed_quote_or_bracket(buf)
            if not unclosed_q and brackets == 0:
                return buf, idx
            if idx >= n:
                raise YamlParseError(f"Line {start_idx}: unclosed flow collection or quote")
            nxt = _strip_yaml_comment(raw_lines[idx]).strip()
            buf = f"{buf} {nxt}".strip()
            idx += 1

    def _is_seq_line(text: str) -> bool:
        return text == "-" or text.startswith("- ")

    def _parse_block_scalar_header(val_raw: str) -> str | None:
        if re.fullmatch(r"[|>][+-]?[1-9]?", val_raw) or re.fullmatch(r"[|>][1-9]?[+-]?", val_raw):
            return val_raw
        return None

    def _parse_sequence(idx: int, seq_indent: int) -> tuple[list[Any], int]:
        items: list[Any] = []
        while True:
            idx = _next_content_idx(idx)
            if idx >= n:
                break
            ind = _line_indent(idx)
            if ind < seq_indent:
                break
            if ind > seq_indent:
                raise YamlParseError(f"Line {idx + 1}: unexpected indentation {ind} (expected {seq_indent})")
            content = _strip_yaml_comment(raw_lines[idx]).lstrip()
            if not _is_seq_line(content):
                break

            rest = content[1:].lstrip(" ")
            dash_offset = len(content) - len(rest) if rest else 2
            item_lineno = idx + 1
            idx += 1

            if not rest:
                nxt = _next_content_idx(idx)
                if nxt >= n or _line_indent(nxt) <= seq_indent:
                    items.append(None)
                else:
                    val, idx = _parse_node(nxt, _line_indent(nxt))
                    items.append(val)
                continue

            bs = _parse_block_scalar_header(rest)
            if bs is not None:
                val, idx = _read_block_scalar(idx, seq_indent, bs)
                items.append(val)
                continue

            kv = _split_yaml_mapping_line(rest, item_lineno)
            if kv is not None:
                map_indent = seq_indent + dash_offset
                k_raw, v_raw = kv
                key = _parse_yaml_scalar(k_raw, item_lineno, allow_yaml11_on_bool=True)
                mapping: dict[Any, Any] = {}
                bs_v = _parse_block_scalar_header(v_raw)
                if bs_v is not None:
                    mapping[key], idx = _read_block_scalar(idx, map_indent, bs_v)
                elif v_raw:
                    full_v, idx = _consume_flow_continuation(idx, v_raw)
                    mapping[key] = _parse_yaml_scalar(full_v, item_lineno)
                else:
                    nxt = _next_content_idx(idx)
                    if nxt < n:
                        n_ind = _line_indent(nxt)
                        n_txt = _strip_yaml_comment(raw_lines[nxt]).lstrip()
                        if n_ind > map_indent or (n_ind == map_indent and _is_seq_line(n_txt)):
                            mapping[key], idx = _parse_node(nxt, n_ind)
                        else:
                            mapping[key] = None
                    else:
                        mapping[key] = None

                # Continue parsing sibling keys at map_indent
                more_map, idx = _parse_mapping_entries(idx, map_indent, existing=mapping)
                items.append(more_map)
                continue

            full_val, idx = _consume_flow_continuation(idx, rest)
            items.append(_parse_yaml_scalar(full_val, item_lineno))
        return items, idx

    def _parse_mapping_entries(
        idx: int,
        map_indent: int,
        existing: dict[Any, Any] | None = None,
    ) -> tuple[dict[Any, Any], int]:
        mapping: dict[Any, Any] = existing if existing is not None else {}
        while True:
            idx = _next_content_idx(idx)
            if idx >= n:
                break
            ind = _line_indent(idx)
            if ind < map_indent:
                break
            if ind > map_indent:
                raise YamlParseError(f"Line {idx + 1}: unexpected indentation {ind} (expected {map_indent})")
            content = _strip_yaml_comment(raw_lines[idx]).lstrip()
            if _is_seq_line(content):
                break
            lineno = idx + 1
            kv = _split_yaml_mapping_line(content, lineno)
            if kv is None:
                raise YamlParseError(f"Line {lineno}: expected 'key: value' mapping entry, got {content!r}")
            k_raw, v_raw = kv
            key = _parse_yaml_scalar(k_raw, lineno, allow_yaml11_on_bool=True)
            if key in mapping:
                raise YamlParseError(f"Line {lineno}: duplicate mapping key {key!r}")
            idx += 1

            bs = _parse_block_scalar_header(v_raw)
            if bs is not None:
                mapping[key], idx = _read_block_scalar(idx, map_indent, bs)
            elif v_raw:
                full_v, idx = _consume_flow_continuation(idx, v_raw)
                mapping[key] = _parse_yaml_scalar(full_v, lineno)
            else:
                nxt = _next_content_idx(idx)
                if nxt >= n:
                    mapping[key] = None
                else:
                    n_ind = _line_indent(nxt)
                    n_txt = _strip_yaml_comment(raw_lines[nxt]).lstrip()
                    if n_ind > map_indent or (n_ind == map_indent and _is_seq_line(n_txt)):
                        mapping[key], idx = _parse_node(nxt, n_ind)
                    else:
                        mapping[key] = None
        return mapping, idx

    def _parse_node(idx: int, expected_indent: int) -> tuple[Any, int]:
        idx = _next_content_idx(idx)
        if idx >= n:
            return None, idx
        content = _strip_yaml_comment(raw_lines[idx]).lstrip()
        if _is_seq_line(content):
            return _parse_sequence(idx, expected_indent)
        if _split_yaml_mapping_line(content, idx + 1) is not None:
            return _parse_mapping_entries(idx, expected_indent)
        full_val, next_i = _consume_flow_continuation(idx + 1, content)
        return _parse_yaml_scalar(full_val, idx + 1), next_i

    first = _next_content_idx(0)
    if first >= n:
        return None
    root_indent = _line_indent(first)
    doc, end_idx = _parse_node(first, root_indent)
    leftover = _next_content_idx(end_idx)
    if leftover < n:
        raise YamlParseError(f"Line {leftover + 1}: unexpected trailing YAML content")
    return doc


def load_yaml_file(
    ctx: CheckContext,
    path: Path,
    run_ruby_check: bool = True,
) -> tuple[Any | None, str | None]:
    if not path.is_file():
        return None, f"Missing YAML file: {path}"
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        return None, f"Failed to read {path}: {exc}"

    try:
        doc = parse_yaml_subset(text)
    except YamlParseError as exc:
        return None, f"YAML parse error in {path}: {exc}"

    if run_ruby_check:
        ruby = ctx.which("ruby")
        if ruby:
            res = ctx.run(
                [
                    ruby,
                    "-ryaml",
                    "-e",
                    "YAML.safe_load(File.read(ARGV[0]), permitted_classes: [], aliases: true)",
                    str(path),
                ],
                timeout=30.0,
            )
            if res.returncode != 0:
                return None, f"ruby YAML.safe_load rejected {path}: {res.combined}"

    return doc, None


def get_yaml_on_section(doc: dict[Any, Any]) -> Any:
    """Resolve GitHub Actions `on:` trigger accounting for YAML 1.1 `True` key."""
    if "on" in doc:
        return doc["on"]
    if True in doc:
        return doc[True]
    return None


def _subst_matrix(value: Any, matrix_vars: dict[str, Any]) -> Any:
    if isinstance(value, str):
        out = value
        for mk, mv in matrix_vars.items():
            out = re.sub(
                r"\$\{\{\s*matrix\." + re.escape(mk) + r"\s*\}\}",
                str(mv),
                out,
            )
        return out
    if isinstance(value, list):
        return [_subst_matrix(v, matrix_vars) for v in value]
    if isinstance(value, dict):
        return {k: _subst_matrix(v, matrix_vars) for k, v in value.items()}
    return value


def expand_ci_jobs(doc: dict[Any, Any]) -> list[dict[str, Any]]:
    """Expand `jobs` (including `strategy.matrix`) into concrete job definitions."""
    jobs = doc.get("jobs")
    if not isinstance(jobs, dict):
        return []

    expanded: list[dict[str, Any]] = []
    for job_name, job_cfg in jobs.items():
        if not isinstance(job_cfg, dict):
            continue
        strategy = job_cfg.get("strategy")
        matrix = strategy.get("matrix") if isinstance(strategy, dict) else None

        matrix_combos: list[dict[str, Any]] = []
        if isinstance(matrix, dict):
            axes: dict[str, list[Any]] = {}
            for k, v in matrix.items():
                if k in ("include", "exclude"):
                    continue
                if isinstance(v, list) and v:
                    axes[str(k)] = v
            if axes:
                keys = list(axes.keys())
                for prod in itertools.product(*(axes[k] for k in keys)):
                    matrix_combos.append(dict(zip(keys, prod)))
            excludes = matrix.get("exclude")
            if isinstance(excludes, list):
                filtered: list[dict[str, Any]] = []
                for combo in matrix_combos:
                    excluded = any(
                        isinstance(ex, dict) and all(combo.get(ek) == ev for ek, ev in ex.items())
                        for ex in excludes
                    )
                    if not excluded:
                        filtered.append(combo)
                matrix_combos = filtered
            includes = matrix.get("include")
            if isinstance(includes, list):
                if not matrix_combos:
                    for inc in includes:
                        if isinstance(inc, dict):
                            matrix_combos.append(dict(inc))
                else:
                    for inc in includes:
                        if isinstance(inc, dict):
                            # Attach matching extra keys or add new combo
                            matched = False
                            for combo in matrix_combos:
                                if all(combo.get(ik) == iv for ik, iv in inc.items() if ik in combo):
                                    combo.update(inc)
                                    matched = True
                            if not matched:
                                matrix_combos.append(dict(inc))

        if not matrix_combos:
            matrix_combos = [{}]

        for combo in matrix_combos:
            concrete = _subst_matrix(job_cfg, combo)
            concrete["_job_name"] = str(job_name)
            concrete["_matrix"] = combo
            expanded.append(concrete)
    return expanded


def strip_shell_comments(text: str) -> str:
    """Strip shell `#` comments outside single/double quotes while preserving newlines."""
    lines = text.split("\n")
    out_lines: list[str] = []
    in_sq = False
    in_dq = False
    for line in lines:
        i = 0
        n = len(line)
        cut = n
        while i < n:
            ch = line[i]
            if ch == "\\" and not in_sq:
                i += 2
                continue
            if ch == "'" and not in_dq:
                in_sq = not in_sq
            elif ch == '"' and not in_sq:
                in_dq = not in_dq
            elif ch == "#" and not in_sq and not in_dq:
                if i == 0 or line[i - 1].isspace() or line[i - 1] in ";|&(":
                    cut = i
                    break
            i += 1
        out_lines.append(line[:cut])
    return "\n".join(out_lines)


def split_shell_clauses(run_script: str) -> list[tuple[str, str]]:
    """Join continuations, strip `#` comments, and split into (clause, trailing_op) tuples."""
    joined = re.sub(r"\\\r?\n", " ", run_script)
    cleaned = strip_shell_comments(joined)
    clauses: list[tuple[str, str]] = []
    for raw_line in cleaned.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        in_sq = False
        in_dq = False
        start = 0
        i = 0
        n = len(line)
        while i < n:
            ch = line[i]
            if ch == "\\" and not in_sq:
                i += 2
                continue
            if ch == "'" and not in_dq:
                in_sq = not in_sq
            elif ch == '"' and not in_sq:
                in_dq = not in_dq
            elif not in_sq and not in_dq:
                if line[i : i + 2] in ("&&", "||"):
                    op = line[i : i + 2]
                    piece = line[start:i].strip()
                    if piece:
                        clauses.append((piece, op))
                    i += 2
                    start = i
                    continue
                if ch == ";":
                    piece = line[start:i].strip()
                    if piece:
                        clauses.append((piece, ";"))
                    i += 1
                    start = i
                    continue
            i += 1
        tail = line[start:].strip()
        if tail:
            clauses.append((tail, ""))
    return clauses


def normalize_shell_commands(run_script: str) -> list[str]:
    """Normalize line continuations, strip comments, and split a `run:` script into clauses."""
    return [clause for clause, _ in split_shell_clauses(run_script)]


def _split_shell_pipeline(clause: str) -> list[str]:
    stages: list[str] = []
    in_sq = False
    in_dq = False
    start = 0
    i = 0
    n = len(clause)
    while i < n:
        ch = clause[i]
        if ch == "\\" and not in_sq:
            i += 2
            continue
        if ch == "'" and not in_dq:
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "|" and not in_sq and not in_dq:
            if clause[i : i + 2] == "||":
                i += 2
                continue
            stage = clause[start:i].strip()
            if stage:
                stages.append(stage)
            i += 1
            start = i
            continue
        i += 1
    tail = clause[start:].strip()
    if tail:
        stages.append(tail)
    return stages


def _tokenize_shell_words(stage: str) -> list[tuple[str, str]]:
    """Return list of (raw_word, unquoted_word) preserving ${{ ... }} blocks."""
    words: list[tuple[str, str]] = []
    i = 0
    n = len(stage)
    while i < n:
        while i < n and stage[i].isspace():
            i += 1
        if i >= n:
            break
        raw_buf: list[str] = []
        uq_buf: list[str] = []
        in_sq = False
        in_dq = False
        while i < n:
            ch = stage[i]
            if not in_sq and not in_dq and ch.isspace():
                break
            if not in_sq and stage.startswith("${{", i):
                end_expr = stage.find("}}", i + 3)
                if end_expr != -1:
                    chunk = stage[i : end_expr + 2]
                    raw_buf.append(chunk)
                    uq_buf.append(chunk)
                    i = end_expr + 2
                    continue
            if ch == "\\" and not in_sq and i + 1 < n:
                raw_buf.append(stage[i : i + 2])
                uq_buf.append(stage[i + 1])
                i += 2
                continue
            if ch == "'" and not in_dq:
                in_sq = not in_sq
                raw_buf.append(ch)
                i += 1
                continue
            if ch == '"' and not in_sq:
                in_dq = not in_dq
                raw_buf.append(ch)
                i += 1
                continue
            raw_buf.append(ch)
            uq_buf.append(ch)
            i += 1
        words.append(("".join(raw_buf), "".join(uq_buf)))
    return words


def parse_shell_cargo_command(clause: str) -> tuple[dict[str, str], str, str] | None:
    """Parse a shell clause for a command-position `cargo <subcmd> ...` invocation.

    Returns (inline_env, subcmd, args_str) or None if not a cargo command (e.g. `echo "cargo ..."`).
    """
    prefixes = {"then", "do", "else", "elif", "!", "exec", "command", "time", "env"}
    for stage in _split_shell_pipeline(clause):
        cleaned_stage = stage.lstrip()
        while cleaned_stage.startswith("("):
            cleaned_stage = cleaned_stage[1:].lstrip()
        words = _tokenize_shell_words(cleaned_stage)
        inline_env: dict[str, str] = {}
        idx = 0
        while idx < len(words):
            raw_w, uq_w = words[idx]
            if uq_w in prefixes and raw_w == uq_w:
                idx += 1
                continue
            eq_pos = raw_w.find("=")
            if eq_pos > 0:
                key = raw_w[:eq_pos]
                if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
                    inline_env[key] = uq_w[eq_pos + 1 :]
                    idx += 1
                    continue
            break
        if idx >= len(words):
            continue
        _, cmd_name = words[idx]
        if cmd_name.rsplit("/", 1)[-1] != "cargo":
            continue
        idx += 1
        while idx < len(words) and words[idx][1].startswith("+"):
            idx += 1
        if idx >= len(words):
            continue
        subcmd = words[idx][1]
        if not re.fullmatch(r"[a-z][a-z0-9_-]*", subcmd):
            continue
        args_str = " ".join(uq for _, uq in words[idx + 1 :])
        return (inline_env, subcmd, args_str)
    return None


def collect_job_env(doc: dict[Any, Any], job: dict[str, Any], step: dict[str, Any] | None = None) -> dict[str, str]:
    merged: dict[str, str] = {}
    for container in (doc, job, step):
        if isinstance(container, dict) and isinstance(container.get("env"), dict):
            for k, v in container["env"].items():
                merged[str(k)] = "" if v is None else str(v)
    return merged
