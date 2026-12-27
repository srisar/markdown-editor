use mdcore::update::{is_newer, version_in};

#[test]
fn the_version_is_found_in_the_answer() {
    let answer = r#"{"url":"https://x/1","tag_name":"v0.3.0","name":"Markdown Editor v0.3.0","draft":false}"#;
    assert_eq!(version_in(answer), Some("0.3.0"));
    assert_eq!(version_in("{ \"tag_name\" : \"12.0.7\" }"), Some("12.0.7"));
}

#[test]
fn anything_else_is_no_version() {
    for answer in [
        "", "{}", r#"{"message":"Not Found"}"#, r#"{"tag_name":null}"#, r#"{"tag_name":"v1.2"}"#, r#"{"tag_name":"v1.2.3"#,
        r#"{"tag_name":"v1.2.3.4"}"#, r#"{"tag_name":"v1.2.x"}"#, r#"{"tag_name":"v+1.2.3"}"#, r#"{"tag_name":"v1..3"}"#,
        r#"{"tag_name":"v1.2.99999999999"}"#, r#"{"tag_name":"nightly"}"#,
    ] {
        assert_eq!(version_in(answer), None, "{answer}");
    }
}

#[test]
fn versions_are_compared_as_numbers() {
    assert!(is_newer("0.3.1", "0.3.0") && is_newer("0.10.0", "0.9.9") && is_newer("1.0.0", "0.99.0"));
    assert!(!is_newer("0.3.0", "0.3.0") && !is_newer("0.2.9", "0.3.0") && !is_newer("x", "0.3.0"));
}
