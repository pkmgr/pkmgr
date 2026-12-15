use std::fs;
use std::path::PathBuf;

pub(crate) fn tempdir() -> tempfile::TempDir {
    let root = std::env::var_os("TMPDIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/tmp")))
        .expect("TMPDIR or HOME must be set");
    let runs = root
        .join(crate::core::build_info::INTERNAL_ORG)
        .join(crate::core::build_info::INTERNAL_NAME)
        .join("runs");
    fs::create_dir_all(&runs).expect("create project-scoped test directory");
    tempfile::Builder::new()
        .prefix(&format!("{}-", crate::core::build_info::INTERNAL_NAME))
        .tempdir_in(runs)
        .expect("create temporary directory")
}
