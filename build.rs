use std::env;
use std::fs;
use std::path::Path;

fn main() {
    for path in ["site.txt", "IDEA.md", "AI.md"] {
        println!("cargo:rerun-if-changed={path}");
    }
    for key in ["VERSION", "COMMIT_ID", "BUILD_EPOCH"] {
        println!("cargo:rerun-if-env-changed={key}");
    }

    let version = env::var("VERSION")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "devel".into());
    let commit_id = env::var("COMMIT_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "N/A".into());
    let build_epoch = env::var("BUILD_EPOCH")
        .ok()
        .filter(|value| value.parse::<i64>().is_ok())
        .unwrap_or_else(|| "0".into());

    println!("cargo:rustc-env=APP_VERSION={version}");
    println!(
        "cargo:rustc-env=APP_TEMPLATE_VERSION={}",
        template_version()
    );
    println!("cargo:rustc-env=APP_COMMIT_ID={commit_id}");
    println!("cargo:rustc-env=APP_BUILD_EPOCH={build_epoch}");
    println!("cargo:rustc-env=APP_OFFICIAL_SITE={}", official_site());
    println!(
        "cargo:rustc-env=APP_INTERNAL_NAME={}",
        idea_value("internal_name").unwrap_or_else(|| "pkmgr".into())
    );
    println!(
        "cargo:rustc-env=APP_INTERNAL_ORG={}",
        idea_value("internal_org").unwrap_or_else(|| "pkmgr".into())
    );
}

fn official_site() -> String {
    let site_file = Path::new("site.txt");
    if let Ok(site) = fs::read_to_string(site_file) {
        let site = site.lines().next().unwrap_or("").trim();
        if !site.is_empty() {
            return site.to_owned();
        }
    }

    idea_value("official_site").unwrap_or_default()
}

fn idea_value(key: &str) -> Option<String> {
    fs::read_to_string("IDEA.md")
        .ok()?
        .lines()
        .find_map(|line| {
            let (candidate, value) = line.split_once(':')?;
            (candidate.trim() == key).then(|| value.trim().to_owned())
        })
        .filter(|value| !value.is_empty())
}

fn template_version() -> String {
    fs::read_to_string("AI.md")
        .ok()
        .and_then(|content| content.lines().next().map(str::to_owned))
        .and_then(|title| {
            title
                .rsplit_once(" - 0.0.")
                .map(|(_, version)| version.to_owned())
        })
        .filter(|version| version.len() == 12 && version.bytes().all(|byte| byte.is_ascii_digit()))
        .unwrap_or_else(|| panic!("AI.md title must end with a 12-digit template version"))
}
