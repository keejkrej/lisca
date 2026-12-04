//! The new control surface must not reintroduce the deleted transport shape.

use std::{fs, path::Path};

#[test]
fn control_sources_have_no_openapi_include_and_no_app_route_calls() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in fs::read_dir(&src).expect("read src") {
        let entry = entry.expect("entry");
        if entry.path().extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let path = entry.path();
        let text = fs::read_to_string(&path).expect("read source");
        assert!(
            !(text.contains("include_str!") && text.to_ascii_lowercase().contains("openapi")),
            "{} includes an OpenAPI document",
            path.display()
        );
        assert!(
            !text.contains("\"/app/") && !text.contains("'/app/"),
            "{} calls an /app route",
            path.display()
        );
    }
}
