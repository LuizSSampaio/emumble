use crate::updater::ReleaseVersion;

fn v(raw: &str) -> ReleaseVersion {
    ReleaseVersion::parse(raw).expect("valid version")
}

#[test]
fn parses_prefixed_and_suffixed_versions() {
    let base = v("1.2.3");
    assert_eq!(v("v1.2.3"), base);
    assert_eq!(v("V1.2.3"), base);
    assert_eq!(v(" 1.2.3 "), base);
    assert_eq!(ReleaseVersion::parse("1.2.3+build.5").expect("build"), base);
}

#[test]
fn compares_numeric_components_and_prereleases() {
    assert!(v("0.2.0").is_newer_than(&v("0.1.9")));
    assert!(v("v1.0.0").is_newer_than(&v("0.99.99")));
    assert!(v("1.2.10").is_newer_than(&v("1.2.9")));
    assert!(!v("1.2.3").is_newer_than(&v("1.2.3")));
    assert!(!v("1.2.2").is_newer_than(&v("1.2.3")));
    assert!(v("1.2.3").is_newer_than(&v("1.2.3-beta.2")));
    assert!(v("1.2.3-beta.2").is_newer_than(&v("1.2.3-beta.1")));
    assert!(v("1.2.3-beta.1").is_newer_than(&v("1.2.3-alpha.9")));
    assert!(v("1.2.3-alpha.1").is_newer_than(&v("1.2.3-alpha")));
    assert!(v("1.2.3-alpha").is_newer_than(&v("1.2.3-1")));
    assert!(v("1.2.3-beta.10").is_newer_than(&v("1.2.3-beta.2")));
}

#[test]
fn rejects_malformed_versions() {
    for bad in [
        "",
        "   ",
        "v",
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "1..3",
        "1.2.3-",
        "1.2.3+",
        "1.2.3-beta..1",
        "1.2.3-beta_1",
        "1.2.3 beta",
    ] {
        assert!(
            ReleaseVersion::parse(bad).is_err(),
            "expected parse failure for {bad:?}"
        );
    }
}
