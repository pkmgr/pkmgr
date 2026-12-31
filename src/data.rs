use include_dir::{Dir, include_dir};

static EMBEDDED_DATA: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/src/data");

pub(crate) fn embedded_text(path: &str) -> &'static str {
    EMBEDDED_DATA
        .get_file(path)
        .and_then(|file| file.contents_utf8())
        .unwrap_or_else(|| panic!("missing or invalid embedded data file: {path}"))
}
