use std::env;
use std::fs;
use std::path::Path;

#[path = "src/cores/boolean.rs"]
mod boolean;

fn main() {
    for path in ["site.txt", "IDEA.md", "AI.md", "SPEC.md"] {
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
    let reset = app_reset_config();
    println!("cargo:rustc-env=PKMGR_SPEC_VERSION={}", reset.spec_version);
    println!("cargo:rustc-env=APP_RESET={}", reset.enabled);
    println!("cargo:rustc-env=APP_RESET_CUTOFF={}", reset.cutoff);
    println!(
        "cargo:rustc-env=APP_BASE_RESET_CUTOFF={}",
        reset.base_cutoff
    );
    println!(
        "cargo:rustc-env=APP_SPEC_RESET_CUTOFF={}",
        reset.spec_reset_cutoff.unwrap_or_default()
    );
    println!(
        "cargo:rustc-env=APP_RESET_FLOOR={}",
        reset.reset_floor.unwrap_or_default()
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

struct AppResetBuild {
    enabled: bool,
    cutoff: String,
    base_cutoff: String,
    spec_version: String,
    spec_reset_cutoff: Option<String>,
    reset_floor: Option<String>,
}

fn app_reset_config() -> AppResetBuild {
    let spec_version = spec_version();
    let ai_cutoff = reset_cutoff_from_ai();
    let Ok(spec) = fs::read_to_string("SPEC.md") else {
        return reset_disabled(spec_version, ai_cutoff);
    };
    let mut in_section = false;
    let mut in_fence = false;
    let mut in_comment = false;
    let mut values = Vec::new();
    let mut cutoffs = Vec::new();
    let mut floors = Vec::new();
    for source_line in spec.lines() {
        let mut line = source_line;
        let mut visible = String::new();
        loop {
            if in_comment {
                let Some(end) = line.find("-->") else {
                    break;
                };
                line = &line[end + 3..];
                in_comment = false;
            }
            let Some(start) = line.find("<!--") else {
                visible.push_str(line);
                break;
            };
            visible.push_str(&line[..start]);
            line = &line[start + 4..];
            in_comment = true;
        }
        let line = visible.as_str();
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if line.starts_with("## ") {
            if in_section {
                break;
            }
            in_section = line.trim() == "## App reset";
            continue;
        }
        if !in_section || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim() == "app_reset" {
            values.push(value.trim().to_ascii_lowercase());
        } else if key.trim() == "reset_cutoff" {
            cutoffs.push(value.trim().to_owned());
        } else if key.trim() == "reset_floor" {
            floors.push(value.trim().to_owned());
        }
    }
    let app_reset = values.first().is_some_and(|value| {
        values.iter().all(|candidate| candidate == value)
            && boolean::is_truthy(value)
            && !boolean::is_falsey(value)
    });
    let optional_cutoff = if app_reset {
        if cutoffs.iter().any(|candidate| candidate != &cutoffs[0]) {
            panic!("SPEC.md App reset has conflicting reset_cutoff values");
        }
        cutoffs.first().cloned()
    } else {
        None
    };
    if let Some(cutoff) = optional_cutoff.as_deref()
        && !valid_timestamp(cutoff)
    {
        panic!("SPEC.md App reset reset_cutoff must be a valid 12-digit timestamp");
    }
    if floors.iter().any(|candidate| candidate != &floors[0]) {
        panic!("SPEC.md App reset has conflicting reset_floor values");
    }
    let reset_floor = floors.first().cloned();
    if let Some(floor) = reset_floor.as_deref()
        && !valid_timestamp(floor)
    {
        panic!("SPEC.md App reset reset_floor must be a valid 12-digit timestamp");
    }
    let cutoff = if !app_reset {
        reset_floor.clone().unwrap_or_else(|| ai_cutoff.clone())
    } else {
        [
            ai_cutoff.clone(),
            optional_cutoff.clone().unwrap_or_default(),
        ]
        .into_iter()
        .max()
        .expect("reset cutoff candidates are present")
    };
    AppResetBuild {
        enabled: app_reset,
        cutoff,
        base_cutoff: ai_cutoff,
        spec_version,
        spec_reset_cutoff: optional_cutoff,
        reset_floor,
    }
}

fn reset_disabled(spec_version: String, cutoff: String) -> AppResetBuild {
    AppResetBuild {
        enabled: false,
        cutoff: cutoff.clone(),
        base_cutoff: cutoff,
        spec_version,
        spec_reset_cutoff: None,
        reset_floor: None,
    }
}

fn reset_cutoff_from_ai() -> String {
    let ai = fs::read_to_string("AI.md").expect("AI.md is required for reset metadata");
    let line = ai
        .lines()
        .find(|line| line.contains("**The reset cutoff** is `"))
        .expect("AI.md must define the reset cutoff");
    let cutoff = line
        .split("**The reset cutoff** is `")
        .nth(1)
        .and_then(|value| value.get(..12))
        .expect("AI.md reset cutoff must be a 12-digit timestamp");
    if !valid_timestamp(cutoff) {
        panic!("AI.md reset cutoff must be a valid 12-digit timestamp");
    }
    cutoff.to_owned()
}

fn valid_timestamp(value: &str) -> bool {
    if value.len() != 12 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let number = |start, end| value[start..end].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) = (
        number(0, 4),
        number(4, 6),
        number(6, 8),
        number(8, 10),
        number(10, 12),
    ) else {
        return false;
    };
    if year == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    (1..=month_days[(month - 1) as usize]).contains(&day)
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

fn spec_version() -> String {
    fs::read_to_string("AI.md")
        .ok()
        .and_then(|content| content.lines().next().map(str::to_owned))
        .and_then(|title| {
            title
                .rsplit_once(" - 0.0.")
                .map(|(_, version)| version.to_owned())
        })
        .filter(|version| version.len() == 12 && version.bytes().all(|byte| byte.is_ascii_digit()))
        .unwrap_or_else(|| panic!("AI.md title must end with a 12-digit specification version"))
}
