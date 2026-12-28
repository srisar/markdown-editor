use mdcore::update::{is_newer, version_in};

#[test]
fn the_version_is_found_in_the_address() {
    assert_eq!(version_in("https://github.com/srisar/markdown-editor/releases/tag/v0.3.0"), Some("0.3.0"));
    assert_eq!(version_in("https://github.com/a/b/releases/tag/12.0.7\r\n"), Some("12.0.7"));
}

#[test]
fn anything_else_is_no_version() {
    // Without a release, the address is that of the list of releases.
    assert_eq!(version_in("https://github.com/srisar/markdown-editor/releases"), None);
    for tag in ["", "v1.2", "v1.2.3.4", "v1.2.x", "v+1.2.3", "v1..3", "v1.2.99999999999", "nightly", "v1.2.3/x", "v1.2.3?a"] {
        assert_eq!(version_in(&format!("https://github.com/a/b/releases/tag/{tag}")), None, "{tag}");
    }
}

#[test]
fn versions_are_compared_as_numbers() {
    assert!(is_newer("0.3.1", "0.3.0") && is_newer("0.10.0", "0.9.9") && is_newer("1.0.0", "0.99.0"));
    assert!(!is_newer("0.3.0", "0.3.0") && !is_newer("0.2.9", "0.3.0") && !is_newer("x", "0.3.0"));
}
