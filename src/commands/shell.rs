use crate::commands::Cli;
use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::shell::{
    ShellType, completion::CompletionGenerator, detector::ShellDetector,
    integration::ShellIntegration,
};
use crate::ui::output::Output;
use anyhow::{Context, Result};
use clap::Subcommand;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Subcommand, Clone)]
pub enum ShellCommands {
    /// Load shell integration script
    Load {
        /// Shell type (auto-detected if not specified)
        shell: Option<String>,
    },
    /// Generate shell completions
    Completions {
        /// Shell type (bash, zsh, fish, powershell)
        shell: String,
    },
    /// Add ~/.local/bin to PATH
    Add,
    /// Remove ~/.local/bin from PATH
    Remove,
    /// Show shell environment status
    Env,
}

pub async fn execute(
    cmd: ShellCommands,
    _cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    match cmd {
        ShellCommands::Load { shell } => load_integration(shell, output).await,
        ShellCommands::Completions { shell } => generate_completions(&shell, output).await,
        ShellCommands::Add => modify_path(true, output).await,
        ShellCommands::Remove => modify_path(false, output).await,
        ShellCommands::Env => show_environment(output).await,
    }
}

async fn load_integration(shell_name: Option<String>, output: &Output) -> Result<()> {
    let shell = if let Some(name) = shell_name {
        ShellType::parse(&name)?
    } else {
        ShellDetector::detect_default_shell().unwrap_or_else(|_| {
            output.warn(&text("commands.shell.detect_failed"));
            output.info(&text("commands.shell.default_bash_hint"));
            ShellType::Bash
        })
    };

    let integration = ShellIntegration::new(shell.clone(), output.clone());
    let script = integration.generate_script();

    // Output the script for evaluation
    println!("{}", script);

    // Also provide installation instructions on stderr
    if ShellDetector::is_integration_installed(&shell) {
        output.info(&text("commands.shell.integration_installed"));
    } else {
        output.info(&text("commands.shell.install_permanently"));
        output.info(&text_with(
            "commands.shell.install_instruction",
            &[("instruction", &ShellDetector::suggest_installation(&shell))],
        ));
    }

    Ok(())
}

async fn generate_completions(shell_name: &str, output: &Output) -> Result<()> {
    let shell = ShellType::parse(shell_name)?;

    let generator = CompletionGenerator::new(shell.clone());
    let completions = generator.generate()?;

    // Determine where to install
    if let Some(comp_dir) = shell.completion_dir() {
        let comp_path = PathBuf::from(&comp_dir).join("pkmgr");

        output.info(&text_with(
            "commands.shell.installing_completions",
            &[("path", &comp_path.display().to_string())],
        ));

        // Create directory if needed
        fs::create_dir_all(&comp_dir)
            .with_context(|| text("commands.shell.create_completion_directory_failed"))?;

        // Write completion file
        fs::write(&comp_path, completions)
            .with_context(|| text("commands.shell.write_completion_file_failed"))?;

        // Make executable for shells that need it
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&comp_path)?.permissions();
            perms.set_mode(0o644);
            fs::set_permissions(&comp_path, perms)?;
        }

        output.success(&text_with(
            "commands.shell.completions_installed",
            &[("shell", shell.display_name())],
        ));

        // Shell-specific reload instructions
        match shell {
            ShellType::Bash => {
                output.info(&text("commands.shell.reload_bash"));
            }
            ShellType::Zsh => {
                output.info(&text("commands.shell.reload_zsh"));
                output.info(&text("commands.shell.reload_zsh_compinit"));
            }
            ShellType::Fish => {
                output.info(&text("commands.shell.completions_new_shell"));
            }
            _ => {}
        }
    } else {
        // Output to stdout for manual installation
        println!("{}", completions);
        output.info(&text_with(
            "commands.shell.no_completion_directory",
            &[("shell", shell.display_name())],
        ));
        output.info(&text("commands.shell.save_completion_output"));
    }

    Ok(())
}

async fn modify_path(add: bool, output: &Output) -> Result<()> {
    let shell = ShellDetector::detect_default_shell().unwrap_or(ShellType::Bash);

    let integration = ShellIntegration::new(shell.clone(), output.clone());
    let script = integration.generate_path_script(add);

    // Output the script for evaluation
    println!("{}", script);

    if add {
        output.info(&text("commands.shell.path_add_generated"));
        output.info(&text("commands.shell.path_add_apply"));
    } else {
        output.info(&text("commands.shell.path_remove_generated"));
        output.info(&text("commands.shell.path_remove_apply"));
    }

    Ok(())
}

async fn show_environment(output: &Output) -> Result<()> {
    let shell = ShellDetector::detect_default_shell().unwrap_or(ShellType::Bash);

    let integration = ShellIntegration::new(shell, output.clone());
    integration.display_env();

    Ok(())
}
