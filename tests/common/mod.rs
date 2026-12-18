use std::ffi::OsString;
use std::path::PathBuf;

pub fn project_tempdir() -> tempfile::TempDir {
    let root = project_temp_root(std::env::var_os("TMPDIR"), std::env::var_os("HOME"))
        .expect("TMPDIR or HOME must be set");
    let runs = root
        .join(pkmgr::core::build_info::INTERNAL_ORG)
        .join(pkmgr::core::build_info::INTERNAL_NAME)
        .join("runs");
    std::fs::create_dir_all(&runs).expect("create project-scoped test directory");
    tempfile::Builder::new()
        .prefix(&format!("{}-", pkmgr::core::build_info::INTERNAL_NAME))
        .tempdir_in(runs)
        .expect("create isolated test directory")
}

fn project_temp_root(tempdir: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    tempdir
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(PathBuf::from).map(|path| path.join(".local/tmp")))
}

#[test]
fn project_temp_root_uses_the_specified_home_fallback() {
    let home = OsString::from("/home/test-user");

    assert_eq!(
        project_temp_root(None, Some(home)),
        Some(PathBuf::from("/home/test-user/.local/tmp"))
    );
}

#[test]
fn project_temp_root_uses_the_home_fallback_when_tmpdir_is_empty() {
    let home = OsString::from("/home/test-user");

    assert_eq!(
        project_temp_root(Some(OsString::new()), Some(home)),
        Some(PathBuf::from("/home/test-user/.local/tmp"))
    );
}
