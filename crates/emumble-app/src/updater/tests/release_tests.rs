use crate::updater::{
    ReleaseAsset, UpdateError, UpdatePlatform, parse_github_release, select_asset,
};

fn sample_json(tag: &str) -> String {
    format!(
        r#"{{
          "tag_name": "{tag}",
          "html_url": "https://github.com/LuizSSampaio/emumble/releases/tag/{tag}",
          "assets": [
            {{"name": "emumble-linux-x64", "browser_download_url": "https://github.com/x/emumble-linux-x64", "size": 123, "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}},
            {{"name": "emumble-0.2.0-linux-x64.AppImage", "browser_download_url": "https://github.com/x/emumble.AppImage", "size": 456}},
            {{"name": "emumble_0.2.0_amd64.deb", "browser_download_url": "https://github.com/x/emumble.deb"}},
            {{"name": "emumble-0.2.0-1.x86_64.rpm", "browser_download_url": "https://github.com/x/emumble.rpm"}},
            {{"name": "emumble-windows-x64.exe", "browser_download_url": "https://github.com/x/emumble-windows-x64.exe", "size": 789}},
            {{"name": "emumble-0.2.0-windows-x64-setup.exe", "browser_download_url": "https://github.com/x/setup.exe"}},
            {{"name": "emumble-0.2.0-windows-x64-portable.zip", "browser_download_url": "https://github.com/x/portable.zip"}}
          ]
        }}"#
    )
}

#[test]
fn parses_github_release_and_selects_raw_platform_assets() {
    let release = parse_github_release(&sample_json("v0.2.0")).expect("parse release");
    assert_eq!(release.tag_name, "v0.2.0");
    assert_eq!(release.version, "0.2.0");
    assert_eq!(
        release.html_url.as_deref(),
        Some("https://github.com/LuizSSampaio/emumble/releases/tag/v0.2.0")
    );
    assert_eq!(release.assets.len(), 7);
    let linux = select_asset(&release.assets, UpdatePlatform::Linux).expect("linux asset");
    assert_eq!(linux.name, "emumble-linux-x64");
    assert_eq!(linux.size, Some(123));
    assert!(linux.expected_sha256().expect("digest").is_some());
    let windows = select_asset(&release.assets, UpdatePlatform::Windows).expect("windows asset");
    assert_eq!(windows.name, "emumble-windows-x64.exe");
    assert_eq!(windows.size, Some(789));
}

#[test]
fn parses_minimal_release_and_rejects_bad_metadata() {
    let release = parse_github_release(r#"{"tag_name":"v1.0.0"}"#).expect("minimal release");
    assert_eq!(release.version, "1.0.0");
    assert!(release.assets.is_empty());
    assert!(release.html_url.is_none());
    assert!(parse_github_release(r#"{"tag_name":"v1.2"}"#).is_err());
    assert!(parse_github_release(r#"{"tag_name":"   "}"#).is_err());
    assert!(parse_github_release("{not json").is_err());
    assert!(parse_github_release(r#"{"tag_name":"v1.0.0","assets":"bad"}"#).is_err());
}

#[test]
fn asset_selection_skips_packages_and_reports_missing_compatible_asset() {
    let assets = vec![
        ReleaseAsset {
            name: "emumble-0.2.0-linux-x64.AppImage".to_owned(),
            download_url: "https://example.invalid/appimage".to_owned(),
            size: None,
            digest: None,
        },
        ReleaseAsset {
            name: "emumble-0.2.0-windows-x64-portable.zip".to_owned(),
            download_url: "https://example.invalid/zip".to_owned(),
            size: None,
            digest: None,
        },
    ];
    assert!(matches!(
        select_asset(&assets, UpdatePlatform::Linux),
        Err(UpdateError::NoAsset(_))
    ));
    assert!(matches!(
        select_asset(&assets, UpdatePlatform::Windows),
        Err(UpdateError::NoAsset(_))
    ));
}

#[test]
fn asset_digest_parser_validates_format() {
    let mut asset = ReleaseAsset {
        name: "emumble-linux-x64".to_owned(),
        download_url: "https://example.invalid/x".to_owned(),
        size: None,
        digest: Some("sha256:abcd".to_owned()),
    };
    assert!(matches!(
        asset.expected_sha256(),
        Err(UpdateError::Parse(_))
    ));
    asset.digest = Some("md5:abcd".to_owned());
    assert!(matches!(
        asset.expected_sha256(),
        Err(UpdateError::Parse(_))
    ));
    asset.digest = Some("sha256:nothex".to_owned());
    assert!(matches!(
        asset.expected_sha256(),
        Err(UpdateError::Parse(_))
    ));
    asset.digest = None;
    assert_eq!(asset.expected_sha256().expect("none"), None);
}
