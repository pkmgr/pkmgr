use crate::core::ui_mode::DetectedUiMode;
use crate::ui::theme::{PaletteRole, Theme, ThemeMode};
use anyhow::{Context, Result};
use console::{Color, Style, Term};
use dialoguer::theme::ColorfulTheme;
use dialoguer::{Input, MultiSelect, Select};

pub struct Prompt {
    emoji_enabled: bool,
    ui_mode: DetectedUiMode,
    theme: Theme,
    color_enabled: bool,
}

impl Prompt {
    pub fn new(emoji_enabled: bool) -> Self {
        Self::with_mode(emoji_enabled, DetectedUiMode::Tui)
    }

    pub fn with_mode(emoji_enabled: bool, ui_mode: DetectedUiMode) -> Self {
        let no_color = std::env::var("NO_COLOR").is_ok_and(|value| !value.is_empty());
        let dumb_terminal = std::env::var("TERM").is_ok_and(|value| value == "dumb");
        Self {
            emoji_enabled,
            ui_mode,
            theme: Theme::from_mode(ThemeMode::Dark),
            color_enabled: Term::stdout().is_term() && !no_color && !dumb_terminal,
        }
    }

    pub fn with_theme(
        emoji_enabled: bool,
        ui_mode: DetectedUiMode,
        theme: Theme,
        color_enabled: bool,
    ) -> Self {
        Self {
            emoji_enabled,
            ui_mode,
            theme,
            color_enabled,
        }
    }

    fn dialoguer_theme(&self) -> ColorfulTheme {
        let mut theme = ColorfulTheme::default();
        let style = |role| {
            let color = self
                .theme
                .terminal_palette
                .ansi_index(role)
                .map(Color::Color256)
                .unwrap_or(Color::White);
            Style::new().fg(color).force_styling(self.color_enabled)
        };
        theme.defaults_style = style(PaletteRole::Muted);
        theme.prompt_style = style(PaletteRole::Primary);
        theme.error_style = style(PaletteRole::Error);
        theme.hint_style = style(PaletteRole::Muted);
        theme.values_style = style(PaletteRole::Info);
        theme.active_item_style = style(PaletteRole::Primary);
        theme.inactive_item_style = style(PaletteRole::Muted);
        theme
    }

    fn ensure_interactive(&self, purpose: &str) -> Result<()> {
        if self.ui_mode == DetectedUiMode::Cli {
            if purpose.to_ascii_lowercase().contains("confirmation") {
                anyhow::bail!(
                    "{purpose} is unavailable in CLI mode; use the command's confirmation option, such as `--yes` or `--force`, or select `--ui tui`"
                );
            }
            anyhow::bail!(
                "{purpose} is unavailable in CLI mode; provide it through a command argument where supported or select `--ui tui`"
            );
        }
        Ok(())
    }

    pub fn confirm(&self, message: &str) -> Result<bool> {
        let prompt = if self.emoji_enabled {
            format!("❓ {}", message)
        } else {
            format!("[?] {}", message)
        };
        self.boolean_prompt(&prompt, false)
    }

    pub fn confirm_default_yes(&self, message: &str) -> Result<bool> {
        let prompt = if self.emoji_enabled {
            format!("❓ {}", message)
        } else {
            format!("[?] {}", message)
        };
        self.boolean_prompt(&prompt, true)
    }

    fn boolean_prompt(&self, prompt: &str, default: bool) -> Result<bool> {
        self.ensure_interactive("Confirmation")?;
        let theme = self.dialoguer_theme();
        let default_text = if default { "yes" } else { "no" };
        let reply = Input::<String>::with_theme(&theme)
            .with_prompt(format!(
                "{prompt} (enter a truthy/falsey value; default: {default_text})"
            ))
            .allow_empty(true)
            .validate_with(|value: &String| validate_boolean_reply(value))
            .interact()?;
        parse_boolean_reply(&reply, default)
    }

    pub fn input(&self, message: &str) -> Result<String> {
        self.ensure_interactive("Input")?;
        let prompt = if self.emoji_enabled {
            format!("📝 {}", message)
        } else {
            format!("[INPUT] {}", message)
        };

        let theme = self.dialoguer_theme();
        Ok(Input::with_theme(&theme).with_prompt(prompt).interact()?)
    }

    pub fn input_with_default(&self, message: &str, default: &str) -> Result<String> {
        self.ensure_interactive("Input")?;
        let prompt = if self.emoji_enabled {
            format!("📝 {}", message)
        } else {
            format!("[INPUT] {}", message)
        };

        let theme = self.dialoguer_theme();
        Ok(Input::with_theme(&theme)
            .with_prompt(prompt)
            .default(default.to_string())
            .interact()?)
    }

    pub fn select<T>(&self, message: &str, items: &[T]) -> Result<usize>
    where
        T: ToString,
    {
        self.ensure_interactive("Selection")?;
        let prompt = if self.emoji_enabled {
            format!("🎯 {}", message)
        } else {
            format!("[SELECT] {}", message)
        };

        let theme = self.dialoguer_theme();
        Ok(Select::with_theme(&theme)
            .with_prompt(prompt)
            .items(items)
            .default(0)
            .interact()?)
    }

    pub fn select_with_default<T>(
        &self,
        message: &str,
        items: &[T],
        default_index: usize,
    ) -> Result<usize>
    where
        T: ToString,
    {
        self.ensure_interactive("Selection")?;
        let prompt = if self.emoji_enabled {
            format!("🎨 {message}")
        } else {
            format!("[THEME] {message}")
        };
        let theme = self.dialoguer_theme();
        Ok(Select::with_theme(&theme)
            .with_prompt(prompt)
            .items(items)
            .default(default_index.min(items.len().saturating_sub(1)))
            .interact()?)
    }

    pub fn multiselect<T>(&self, message: &str, items: &[T]) -> Result<Vec<usize>>
    where
        T: ToString,
    {
        self.ensure_interactive("Multi-selection")?;
        let prompt = if self.emoji_enabled {
            format!("☑️ {}", message)
        } else {
            format!("[MULTISELECT] {}", message)
        };

        let theme = self.dialoguer_theme();
        Ok(MultiSelect::with_theme(&theme)
            .with_prompt(prompt)
            .items(items)
            .interact()?)
    }

    pub fn destructive_confirm(&self, message: &str, confirmation_text: &str) -> Result<bool> {
        self.ensure_interactive("Destructive confirmation")?;
        let warning = if self.emoji_enabled {
            "⚠️ DESTRUCTIVE OPERATION".to_string()
        } else {
            "[WARNING] DESTRUCTIVE OPERATION".to_string()
        };

        eprintln!("{}", warning);
        eprintln!("{}", message);

        let theme = self.dialoguer_theme();
        let input: String = Input::with_theme(&theme)
            .with_prompt(format!("Type '{}' to confirm", confirmation_text))
            .interact()?;

        Ok(input == confirmation_text)
    }

    pub fn version_select(&self, versions: &[String], current: Option<&str>) -> Result<usize> {
        self.ensure_interactive("Version selection")?;
        let title = if self.emoji_enabled {
            "🐍 Select Version"
        } else {
            "Select Version"
        };

        println!("╔════════════════════════════════════════════╗");
        println!("║ {} {:28} ║", title, "");
        println!("╟────────────────────────────────────────────╢");

        for (i, version) in versions.iter().enumerate() {
            let marker = if Some(version.as_str()) == current {
                if self.emoji_enabled { "✅" } else { "*" }
            } else {
                " "
            };

            let status = if i == 0 {
                if self.emoji_enabled {
                    "✨ NEW"
                } else {
                    "(latest)"
                }
            } else if version.contains("lts") || version.contains("LTS") {
                if self.emoji_enabled {
                    "🏷️ STABLE"
                } else {
                    "(stable)"
                }
            } else {
                ""
            };

            println!(
                "║ {} {} {:<20} {:<10} ║",
                if i == 0 { "→" } else { " " },
                marker,
                version,
                status
            );
        }

        println!("╟────────────────────────────────────────────╢");
        if let Some(current) = current {
            if self.emoji_enabled {
                println!("║ 📝 Current: {} | 🎯 Project: auto   ║", current);
            } else {
                println!("║ Current: {} | Project: auto              ║", current);
            }
        }
        println!("║ Use ↑↓ to navigate, Enter to select       ║");
        println!("╚════════════════════════════════════════════╝");

        Ok(Select::new().items(versions).default(0).interact()?)
    }

    pub fn usb_device_select(&self, devices: &[(String, String, u64)]) -> Result<usize> {
        self.ensure_interactive("USB device selection")?;
        let title = if self.emoji_enabled {
            "💾 USB Device Setup Wizard"
        } else {
            "USB Device Setup Wizard"
        };

        println!("╔════════════════════════════════════════════════════════╗");
        println!("║ {} {:35} ║", title, "");
        println!("╟────────────────────────────────────────────────────────╢");
        let detected = if self.emoji_enabled {
            "🔍 Detected USB devices:"
        } else {
            "Detected USB devices:"
        };
        println!("║ {:54} ║", detected);
        println!("║ {:54} ║", "");

        for (i, (device, name, size)) in devices.iter().enumerate() {
            println!(
                "║ {}. {} - {} {:10} ║",
                i + 1,
                device,
                name,
                format!("({})", crate::format::size(*size))
            );
            println!(
                "║    └─ {} available, currently formatted ║",
                crate::format::size(*size)
            );
        }

        println!("║ {:54} ║", "");
        let refresh = if self.emoji_enabled {
            "R. 🔄 Refresh device list"
        } else {
            "R. Refresh device list"
        };
        let quit = if self.emoji_enabled {
            "Q. ❌ Quit wizard"
        } else {
            "Q. Quit wizard"
        };
        println!("║ {:54} ║", refresh);
        println!("║ {:54} ║", quit);
        println!("╟────────────────────────────────────────────────────────╢");
        println!("║ Select device [1-{}]: {:26} ║", devices.len(), "");
        println!("╚════════════════════════════════════════════════════════╝");

        let items: Vec<String> = devices
            .iter()
            .map(|(dev, name, size)| format!("{} - {} ({})", dev, name, crate::format::size(*size)))
            .collect();

        Ok(Select::new().items(&items).default(0).interact()?)
    }
}

fn parse_boolean_reply(value: &str, default: bool) -> Result<bool> {
    if value.trim().is_empty() {
        return Ok(default);
    }
    crate::core::boolean::parse(value).context("Prompt returned an unrecognized boolean value")
}

fn validate_boolean_reply(value: &str) -> std::result::Result<(), &'static str> {
    if value.trim().is_empty() || crate::core::boolean::parse(value).is_some() {
        Ok(())
    } else {
        Err("Enter a recognized truthy or falsey value")
    }
}

#[cfg(test)]
mod tests {
    use super::Prompt;
    use crate::core::ui_mode::DetectedUiMode;

    #[test]
    fn boolean_prompt_uses_shared_words_and_defaults_on_empty_reply() {
        assert!(super::parse_boolean_reply("allow", false).expect("truthy reply"));
        assert!(!super::parse_boolean_reply(" DISABLED ", true).expect("falsey reply"));
        assert!(!super::parse_boolean_reply("", false).expect("false default"));
        assert!(super::parse_boolean_reply("  ", true).expect("true default"));
        assert!(super::parse_boolean_reply("maybe", false).is_err());
        assert!(super::validate_boolean_reply("  ").is_ok());
        assert!(super::validate_boolean_reply("aye").is_ok());
        assert!(super::validate_boolean_reply("unknown").is_err());
    }

    #[test]
    fn cli_mode_rejects_all_interactive_prompt_types_before_terminal_io() {
        let prompt = Prompt::with_mode(false, DetectedUiMode::Cli);
        assert!(
            prompt
                .confirm("Continue?")
                .unwrap_err()
                .to_string()
                .contains("--ui tui")
        );
        assert!(prompt.input("Name").is_err());
        assert!(prompt.select("Choice", &["one", "two"]).is_err());
        assert!(prompt.multiselect("Choices", &["one", "two"]).is_err());
        assert!(prompt.destructive_confirm("Delete?", "DELETE").is_err());
    }

    #[test]
    fn tui_prompts_format_both_icon_modes_before_terminal_interaction() {
        for emoji_enabled in [false, true] {
            let prompt = Prompt::with_mode(emoji_enabled, DetectedUiMode::Tui);
            assert!(prompt.confirm("Continue?").is_err());
            assert!(prompt.confirm_default_yes("Continue?").is_err());
            assert!(prompt.input("Name").is_err());
            assert!(prompt.input_with_default("Name", "demo").is_err());
            assert!(prompt.select("Choice", &["one", "two"]).is_err());
            assert!(prompt.multiselect("Choices", &["one", "two"]).is_err());
            assert!(prompt.destructive_confirm("Delete?", "DELETE").is_err());
            assert!(
                prompt
                    .version_select(&["3.12".to_owned(), "lts".to_owned()], Some("3.12"))
                    .is_err()
            );
            assert!(
                prompt
                    .usb_device_select(&[("/dev/sda".into(), "USB drive".into(), 1024)])
                    .is_err()
            );
        }
    }
}
