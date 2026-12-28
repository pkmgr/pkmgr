use anyhow::{Result, bail};

use crate::commands::Cli;

pub fn require_system_scope(cli: &Cli, operation: &str) -> Result<()> {
    if cli.user {
        bail!(
            "{}",
            crate::common::i18n::text_with(
                "commands.scope.user_scope_unavailable",
                &[("operation", operation)]
            )
        );
    }
    if !cli.global {
        bail!(
            "{}",
            crate::common::i18n::text_with(
                "commands.scope.global_required",
                &[("operation", operation)]
            )
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::require_system_scope;
    use crate::commands::Cli;
    use clap::Parser;

    #[test]
    fn native_package_changes_require_an_explicit_global_request() {
        let cli = Cli::try_parse_from(["pkmgr", "install", "curl"]).expect("parse install");
        let error = require_system_scope(&cli, "Package installation")
            .expect_err("default scope must not change system packages");
        assert!(error.to_string().contains("--global"));

        let cli = Cli::try_parse_from(["pkmgr", "--global", "install", "curl"])
            .expect("parse global install");
        require_system_scope(&cli, "Package installation")
            .expect("explicit global scope is allowed");
    }

    #[test]
    fn native_package_changes_reject_user_scope() {
        let cli = Cli::try_parse_from(["pkmgr", "--user", "install", "curl"])
            .expect("parse user install");
        let error = require_system_scope(&cli, "Package installation")
            .expect_err("native package managers do not provide user scope");
        assert!(error.to_string().contains("no user-scope mode"));
    }
}
