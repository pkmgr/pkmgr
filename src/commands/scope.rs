use anyhow::{Result, bail};

use crate::commands::Cli;

pub fn require_system_scope(cli: &Cli, operation: &str) -> Result<()> {
    if cli.user {
        bail!("{operation} uses the native system package manager and has no user-scope mode");
    }
    if !cli.global {
        bail!(
            "{operation} changes system package state; repeat the command with --global and invoke pkmgr with the required administrator privileges"
        );
    }
    Ok(())
}
