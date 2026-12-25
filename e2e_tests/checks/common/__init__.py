"""Shared helpers, parsers, lexers, and data structures for E2E structural checks.

Strictly uses Python 3.12 standard library only (plus optional `ruby -ryaml`
syntax cross-check when `ruby` is installed on PATH).
"""

from __future__ import annotations

from .cargo_meta import (
    build_metadata_maps,
    find_resolve_cycles,
    iter_dep_specs,
    load_toml,
    reachable_pkg_ids,
)
from .ci_yaml import collect_job_env, expand_ci_jobs, get_yaml_on_section, load_yaml_file
from .models import (
    CheckContext,
    CheckResult,
    DOMAIN_CRATES,
    EXPECTED_WORKSPACE_CRATES,
    RUNE_PINNED_REV,
    RUNE_REPO_SUBSTR,
    StatusType,
)
from .nix_bindings import (
    _match_bracket,
    _parse_attr_bindings,
    _scan_nested_attrsets_for_dups,
    _unwrap_rhs_attrset,
)
from .nix_extract import (
    _is_nix_attr_path_tokens,
    expand_nix_expr_tokens,
    extract_nix_list_items,
    extract_nix_string_text,
)
from .nix_lexer import NixSyntaxError, NixToken, lex_nix
from .nix_parser import NixExprSummary, parse_nix_file
from .process import CmdResult, make_headless_env, run_cmd
from .rust_cfg import (
    _CFG_TOKEN_RE,
    _collect_cfg_atoms,
    _eval_cfg,
    _find_matching_delim,
    _inline_mod_name_before_brace,
    _is_cfg_target_os,
    _is_positive_cfg_test,
    _parse_cfg_predicate,
    _qualify_mod_name,
    _scan_rust_item_end,
    _uniquify_empty_kvs,
)
from .rust_lexer import _CHAR_LIT_RE, _KNOWN_TARGET_OS, _is_rust_ident_char, strip_rust_comments_and_strings
from .rust_scan import (
    collect_crate_src_files,
    find_ungated_unsafe_and_extern,
    is_module_gated_by_parent,
    module_prefix_for_file,
    strip_rust_cfg_test_blocks,
)
from .shell_scan import (
    _split_shell_pipeline,
    _tokenize_shell_words,
    normalize_shell_commands,
    parse_shell_cargo_command,
    split_shell_clauses,
    strip_shell_comments,
)
from .yaml_lex import (
    YamlParseError,
    _has_unclosed_quote_or_bracket,
    _split_flow_items,
    _split_yaml_mapping_line,
    _strip_yaml_comment,
)
from .yaml_parser import parse_yaml_subset
from .yaml_scalars import _parse_yaml_flow_list, _parse_yaml_flow_map, _parse_yaml_scalar
from .ci_yaml import _subst_matrix

__all__ = [
    "CheckContext",
    "CheckResult",
    "CmdResult",
    "DOMAIN_CRATES",
    "EXPECTED_WORKSPACE_CRATES",
    "NixExprSummary",
    "NixSyntaxError",
    "NixToken",
    "RUNE_PINNED_REV",
    "RUNE_REPO_SUBSTR",
    "StatusType",
    "YamlParseError",
    "_CFG_TOKEN_RE",
    "_CHAR_LIT_RE",
    "_KNOWN_TARGET_OS",
    "_collect_cfg_atoms",
    "_eval_cfg",
    "_find_matching_delim",
    "_has_unclosed_quote_or_bracket",
    "_inline_mod_name_before_brace",
    "_is_cfg_target_os",
    "_is_nix_attr_path_tokens",
    "_is_positive_cfg_test",
    "_is_rust_ident_char",
    "_match_bracket",
    "_parse_attr_bindings",
    "_parse_cfg_predicate",
    "_parse_yaml_flow_list",
    "_parse_yaml_flow_map",
    "_parse_yaml_scalar",
    "_qualify_mod_name",
    "_scan_nested_attrsets_for_dups",
    "_scan_rust_item_end",
    "_split_flow_items",
    "_split_shell_pipeline",
    "_split_yaml_mapping_line",
    "_strip_yaml_comment",
    "_subst_matrix",
    "_tokenize_shell_words",
    "_uniquify_empty_kvs",
    "_unwrap_rhs_attrset",
    "build_metadata_maps",
    "collect_crate_src_files",
    "collect_job_env",
    "expand_ci_jobs",
    "expand_nix_expr_tokens",
    "extract_nix_list_items",
    "extract_nix_string_text",
    "find_resolve_cycles",
    "find_ungated_unsafe_and_extern",
    "get_yaml_on_section",
    "is_module_gated_by_parent",
    "iter_dep_specs",
    "lex_nix",
    "load_toml",
    "load_yaml_file",
    "make_headless_env",
    "module_prefix_for_file",
    "normalize_shell_commands",
    "parse_nix_file",
    "parse_shell_cargo_command",
    "parse_yaml_subset",
    "reachable_pkg_ids",
    "run_cmd",
    "split_shell_clauses",
    "strip_rust_cfg_test_blocks",
    "strip_rust_comments_and_strings",
    "strip_shell_comments",
]
