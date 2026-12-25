"""Compliant fixture workspace crate writers for self-check suites."""

from __future__ import annotations

from pathlib import Path

from .templates import COMPLIANT_APP_MAIN_RS


def write_workspace_crates(repo_root: Path) -> None:
    crates = repo_root / "crates"

    # emumble-core (with false-positive guard comments/strings for set_var)
    core = crates / "emumble-core"
    (core / "src").mkdir(parents=True, exist_ok=True)
    (core / "Cargo.toml").write_text(
        '[package]\nname = "emumble-core"\nversion.workspace = true\nedition.workspace = true\n',
        encoding="utf-8",
    )
    (core / "src" / "lib.rs").write_text(
        (
            "//! Core domain crate.\n\n"
            "/// Returns project marker without calling std::env::set_var.\n"
            "pub fn core_id() -> &'static str {\n"
            '    let _ignored = "std::env::set_var(\\"X\\", \\"1\\")";\n'
            '    "emumble-core"\n'
            "}\n\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    use super::core_id;\n\n"
            "    #[test]\n"
            "    fn core_id_works() {\n"
            '        assert_eq!(core_id(), "emumble-core");\n'
            "    }\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-mumble (depends on emumble-core + rustls, with #[cfg(test)] todo! guard)
    mumble = crates / "emumble-mumble"
    (mumble / "src").mkdir(parents=True, exist_ok=True)
    (mumble / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-mumble"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\nrustls.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (mumble / "src" / "lib.rs").write_text(
        (
            "//! Mumble protocol crate.\n\n"
            "/// Marker referencing core.\n"
            "pub fn mumble_ok() -> &'static str {\n"
            "    // todo!() and unimplemented!() inside comments must be ignored.\n"
            '    let _msg = "todo!() inside string";\n'
            "    let _ = rustls::marker;\n"
            "    emumble_core::core_id()\n"
            "}\n\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    use super::mumble_ok;\n\n"
            "    #[test]\n"
            "    fn test_mumble() {\n"
            '        if false {\n            todo!();\n        }\n'
            '        assert_eq!(mumble_ok(), "emumble-core");\n'
            "    }\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-audio (with parent #[cfg(target_os = "linux")] mod linux_ffi; guard)
    audio = crates / "emumble-audio"
    (audio / "src").mkdir(parents=True, exist_ok=True)
    (audio / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-audio"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (audio / "src" / "lib.rs").write_text(
        (
            "//! Audio crate.\n\n"
            '#[cfg(target_os = "linux")]\n'
            "mod linux_ffi;\n\n"
            "/// Audio marker.\n"
            "pub fn audio_ok() -> &'static str {\n"
            "    emumble_core::core_id()\n"
            "}\n"
        ),
        encoding="utf-8",
    )
    (audio / "src" / "linux_ffi.rs").write_text(
        (
            "#[allow(dead_code)]\n"
            "pub unsafe fn touch() {\n"
            "    let _x = 1;\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-media (with item-level #[cfg(target_os = "linux")] unsafe block)
    media = crates / "emumble-media"
    (media / "src").mkdir(parents=True, exist_ok=True)
    (media / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-media"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (media / "src" / "lib.rs").write_text(
        (
            "//! Media crate.\n\n"
            "/// Media marker.\n"
            "pub fn media_ok() -> &'static str {\n"
            "    let _sample: i32 = 1;\n"
            '    #[cfg(target_os = "linux")]\n'
            "    {\n"
            "        // Safe gated block\n"
            "        unsafe {\n"
            "            let _v = (&raw const _sample).read();\n"
            "        }\n"
            "    }\n"
            "    emumble_core::core_id()\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-vdo
    vdo = crates / "emumble-vdo"
    (vdo / "src").mkdir(parents=True, exist_ok=True)
    (vdo / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-vdo"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (vdo / "src" / "lib.rs").write_text(
        (
            "//! VDO crate.\n\n"
            "/// VDO marker.\n"
            "pub fn vdo_ok() -> &'static str {\n"
            "    emumble_core::core_id()\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-app
    app = crates / "emumble-app"
    (app / "src").mkdir(parents=True, exist_ok=True)
    (app / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-app"\nversion.workspace = true\nedition.workspace = true\n\n'
            '[lib]\nname = "emumble_app"\npath = "src/lib.rs"\n\n'
            '[[bin]]\nname = "emumble"\npath = "src/main.rs"\n\n'
            "[dependencies]\n"
            "emumble-core.workspace = true\n"
            "emumble-mumble.workspace = true\n"
            "emumble-audio.workspace = true\n"
            "emumble-media.workspace = true\n"
            "emumble-vdo.workspace = true\n"
            "rune.workspace = true\n"
            "rustls.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (app / "src" / "lib.rs").write_text(
        (
            "//! App library.\n\n"
            "/// State marker.\n"
            "#[derive(Debug, Default)]\n"
            "pub struct AppState {\n"
            "    pub connected: bool,\n"
            "}\n"
        ),
        encoding="utf-8",
    )
    (app / "src" / "main.rs").write_text(COMPLIANT_APP_MAIN_RS, encoding="utf-8")
