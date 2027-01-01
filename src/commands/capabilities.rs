use anyhow::{Context, Result};

use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;

pub async fn execute(output: &Output) -> Result<()> {
    let platform = PlatformInfo::detect_async().await?;
    output.print_header(&crate::common::i18n::text("commands.capabilities.header"));
    output.info(&crate::common::i18n::text_with(
        "commands.capabilities.platform",
        &[
            ("platform", &platform.os()),
            (
                "architecture",
                &format!("{:?}", platform.architecture).to_ascii_lowercase(),
            ),
        ],
    ));

    if platform.package_managers.is_empty() {
        output.warn(&crate::common::i18n::text(
            "commands.capabilities.no_managers",
        ));
        return Ok(());
    }

    let mut rows = Vec::new();
    for manager in &platform.package_managers {
        let name = manager_name(manager);
        let manager_platform = PlatformInfo {
            package_managers: vec![manager.clone()],
            ..platform.clone()
        };
        let available = PackageManagerFactory::create(&manager_platform)
            .with_context(|| {
                crate::common::i18n::text("commands.capabilities.manager_create_failed")
            })?
            .is_available()
            .await;
        rows.push(vec![
            name.to_owned(),
            crate::common::i18n::text(if available {
                "ui.boolean.yes"
            } else {
                "ui.boolean.no"
            }),
            crate::common::i18n::text("commands.capabilities.native_operations"),
            capability_note(name),
        ]);
    }
    output.print_table(
        &[
            &crate::common::i18n::text("commands.capabilities.manager"),
            &crate::common::i18n::text("commands.capabilities.available"),
            &crate::common::i18n::text("commands.capabilities.operations"),
            &crate::common::i18n::text("commands.capabilities.details"),
        ],
        &rows,
    );
    Ok(())
}

fn manager_name(manager: &crate::core::platform::PackageManager) -> &'static str {
    use crate::core::platform::PackageManager as Manager;
    match manager {
        Manager::Apt => "apt",
        Manager::Dnf => "dnf",
        Manager::Yum => "yum",
        Manager::Pacman => "pacman",
        Manager::Zypper => "zypper",
        Manager::Apk => "apk",
        Manager::Emerge => "emerge",
        Manager::Xbps => "xbps",
        Manager::Pkg => "pkg",
        Manager::PkgAdd => "pkg_add",
        Manager::Pkgin => "pkgin",
        Manager::Homebrew => "homebrew",
        Manager::MacPorts => "macports",
        Manager::Winget => "winget",
        Manager::Chocolatey => "chocolatey",
        Manager::Scoop => "scoop",
    }
}

fn capability_note(manager: &str) -> String {
    let reverse = matches!(manager, "apt" | "dnf" | "pacman" | "homebrew");
    let reverse_text = crate::common::i18n::text(if reverse {
        "commands.capabilities.reverse_available"
    } else {
        "commands.capabilities.reverse_unavailable"
    });
    crate::common::i18n::text_with(
        "commands.capabilities.manager_note",
        &[("reverse", &reverse_text)],
    )
}
