use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
    Auto,
}

impl ThemeMode {
    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            "auto" => Ok(Self::Auto),
            _ => anyhow::bail!(
                "{}",
                crate::common::i18n::text_with("ui.errors.invalid_theme", &[("value", value)])
            ),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Auto => "auto",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Auto,
            Self::Auto => Self::Dark,
        }
    }

    fn resolve(self, system: Option<SystemTheme>) -> Self {
        match self {
            Self::Auto => match system.unwrap_or(SystemTheme::Dark) {
                SystemTheme::Dark => Self::Dark,
                SystemTheme::Light => Self::Light,
            },
            mode => mode,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SystemTheme {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusColors {
    pub fg: Color,
    pub bg: Color,
    pub border: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteRole {
    Foreground,
    Muted,
    Subtle,
    Disabled,
    OnAccent,
    Primary,
    Success,
    Warning,
    Error,
    Info,
    Border,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalPalette {
    pub foreground: String,
    pub muted: String,
    pub subtle: String,
    pub disabled: String,
    pub on_accent: String,
    pub primary: String,
    pub success: String,
    pub warning: String,
    pub error: String,
    pub info: String,
    pub border: String,
}

impl TerminalPalette {
    pub fn ansi_index(&self, role: PaletteRole) -> Option<u8> {
        let value = match role {
            PaletteRole::Foreground => &self.foreground,
            PaletteRole::Muted => &self.muted,
            PaletteRole::Subtle => &self.subtle,
            PaletteRole::Disabled => &self.disabled,
            PaletteRole::OnAccent => &self.on_accent,
            PaletteRole::Primary => &self.primary,
            PaletteRole::Success => &self.success,
            PaletteRole::Warning => &self.warning,
            PaletteRole::Error => &self.error,
            PaletteRole::Info => &self.info,
            PaletteRole::Border => &self.border,
        };
        value.parse().ok().filter(|index| *index <= 15)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub mode: ThemeMode,
    pub bg: Color,
    pub bg_subtle: Color,
    pub bg_elevated: Color,
    pub bg_overlay: Color,
    pub bg_inset: Color,
    pub fg: Color,
    pub fg_muted: Color,
    pub fg_subtle: Color,
    pub fg_disabled: Color,
    pub fg_on_accent: Color,
    pub fg_link: Color,
    pub border_subtle: Color,
    pub border: Color,
    pub border_strong: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub accent_subtle: Color,
    pub accent_fg: Color,
    pub success: StatusColors,
    pub warning: StatusColors,
    pub error: StatusColors,
    pub info: StatusColors,
    pub terminal_palette: TerminalPalette,
}

impl Theme {
    pub fn from_mode(mode: ThemeMode) -> Self {
        let mode = match mode {
            ThemeMode::Auto => mode.resolve(detect_system_theme()),
            explicit => explicit,
        };
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
            ThemeMode::Auto => Self::dark(),
        }
    }

    pub fn from_setting(setting: &str) -> anyhow::Result<Self> {
        Ok(Self::from_mode(ThemeMode::parse(setting)?))
    }

    pub fn true_color(&self, role: PaletteRole) -> Color {
        match role {
            PaletteRole::Foreground => self.fg,
            PaletteRole::Muted => self.fg_muted,
            PaletteRole::Subtle => self.fg_subtle,
            PaletteRole::Disabled => self.fg_disabled,
            PaletteRole::OnAccent => self.fg_on_accent,
            PaletteRole::Primary => self.accent_fg,
            PaletteRole::Success => self.success.fg,
            PaletteRole::Warning => self.warning.fg,
            PaletteRole::Error => self.error.fg,
            PaletteRole::Info => self.info.fg,
            PaletteRole::Border => self.border,
        }
    }

    fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            bg: rgb(0x28, 0x2a, 0x36),
            bg_subtle: rgb(0x21, 0x22, 0x2c),
            bg_elevated: rgb(0x2b, 0x2d, 0x3a),
            bg_overlay: rgb(0x34, 0x37, 0x46),
            bg_inset: rgb(0x1e, 0x1f, 0x29),
            fg: rgb(0xf8, 0xf8, 0xf2),
            fg_muted: rgb(0xa3, 0xa9, 0xcc),
            fg_subtle: rgb(0x7b, 0x83, 0xad),
            fg_disabled: rgb(0x56, 0x5f, 0x89),
            fg_on_accent: rgb(0x28, 0x2a, 0x36),
            fg_link: rgb(0xbd, 0x93, 0xf9),
            border_subtle: rgb(0x2b, 0x2d, 0x3a),
            border: rgb(0x44, 0x47, 0x5a),
            border_strong: rgb(0xa3, 0xa9, 0xcc),
            accent: rgb(0xbd, 0x93, 0xf9),
            accent_hover: rgb(0xca, 0xa9, 0xfa),
            accent_pressed: rgb(0xa6, 0x79, 0xf2),
            accent_subtle: rgb(0x3d, 0x3a, 0x5c),
            accent_fg: rgb(0xbd, 0x93, 0xf9),
            success: status(
                rgb(0x50, 0xfa, 0x7b),
                rgb(0x16, 0x28, 0x1d),
                rgb(0x2f, 0xa8, 0x55),
            ),
            warning: status(
                rgb(0xff, 0xb8, 0x6c),
                rgb(0x2e, 0x21, 0x13),
                rgb(0xd6, 0x8f, 0x3e),
            ),
            error: status(
                rgb(0xff, 0x55, 0x55),
                rgb(0x2e, 0x16, 0x16),
                rgb(0xd6, 0x3f, 0x3f),
            ),
            info: status(
                rgb(0x8b, 0xe9, 0xfd),
                rgb(0x16, 0x28, 0x2a),
                rgb(0x4f, 0xc4, 0xdc),
            ),
            terminal_palette: terminal_palette_dark(),
        }
    }

    fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            bg: rgb(0xff, 0xff, 0xff),
            bg_subtle: rgb(0xf6, 0xf8, 0xfa),
            bg_elevated: rgb(0xff, 0xff, 0xff),
            bg_overlay: rgb(0xff, 0xff, 0xff),
            bg_inset: rgb(0xea, 0xee, 0xf2),
            fg: rgb(0x1f, 0x23, 0x28),
            fg_muted: rgb(0x63, 0x6c, 0x76),
            fg_subtle: rgb(0x81, 0x8b, 0x98),
            fg_disabled: rgb(0xad, 0xb5, 0xc0),
            fg_on_accent: rgb(0xff, 0xff, 0xff),
            fg_link: rgb(0x09, 0x69, 0xda),
            border_subtle: rgb(0xea, 0xee, 0xf2),
            border: rgb(0xd0, 0xd7, 0xde),
            border_strong: rgb(0x63, 0x6c, 0x76),
            accent: rgb(0x09, 0x69, 0xda),
            accent_hover: rgb(0x08, 0x60, 0xca),
            accent_pressed: rgb(0x05, 0x50, 0xae),
            accent_subtle: rgb(0xdd, 0xf4, 0xff),
            accent_fg: rgb(0x09, 0x69, 0xda),
            success: status(
                rgb(0x1a, 0x7f, 0x37),
                rgb(0xda, 0xfb, 0xe1),
                rgb(0x82, 0xcf, 0xb0),
            ),
            warning: status(
                rgb(0x9a, 0x67, 0x00),
                rgb(0xff, 0xf8, 0xc5),
                rgb(0xd4, 0xa7, 0x2c),
            ),
            error: status(
                rgb(0xd1, 0x24, 0x2f),
                rgb(0xff, 0xeb, 0xe9),
                rgb(0xcf, 0x22, 0x2e),
            ),
            info: status(
                rgb(0x09, 0x69, 0xda),
                rgb(0xdd, 0xf4, 0xff),
                rgb(0x54, 0xae, 0xff),
            ),
            terminal_palette: terminal_palette_light(),
        }
    }
}

pub fn terminal_palette_dark() -> TerminalPalette {
    TerminalPalette {
        foreground: "15".into(),
        muted: "7".into(),
        subtle: "8".into(),
        disabled: "8".into(),
        on_accent: "0".into(),
        primary: "13".into(),
        success: "10".into(),
        warning: "11".into(),
        error: "9".into(),
        info: "12".into(),
        border: "13".into(),
    }
}

pub fn terminal_palette_light() -> TerminalPalette {
    TerminalPalette {
        foreground: "0".into(),
        muted: "8".into(),
        subtle: "8".into(),
        disabled: "8".into(),
        on_accent: "15".into(),
        primary: "4".into(),
        success: "2".into(),
        warning: "3".into(),
        error: "1".into(),
        info: "4".into(),
        border: "4".into(),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
#[zbus::proxy(
    interface = "org.freedesktop.portal.Settings",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait DesktopSettings {
    async fn read_one(&self, namespace: &str, key: &str) -> zbus::Result<zbus::OwnedVariant>;
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
fn detect_system_theme() -> Option<SystemTheme> {
    std::thread::Builder::new()
        .name("pkmgr-theme-detection".into())
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()?
                .block_on(async {
                    let connection = zbus::Connection::session().await.ok()?;
                    let portal = DesktopSettingsProxy::new(&connection).await.ok()?;
                    let scheme: u32 = portal
                        .read_one("org.freedesktop.appearance", "color-scheme")
                        .await
                        .ok()?
                        .try_into()
                        .ok()?;
                    portal_theme(scheme)
                })
        })
        .ok()?
        .join()
        .ok()?
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
fn portal_theme(color_scheme: u32) -> Option<SystemTheme> {
    match color_scheme {
        1 => Some(SystemTheme::Dark),
        2 => Some(SystemTheme::Light),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn detect_system_theme() -> Option<SystemTheme> {
    use std::{mem::size_of, ptr::null_mut};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = "AppsUseLightTheme"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    if status != 0 || size != size_of::<u32>() as u32 {
        return None;
    }
    windows_theme(value)
}

#[cfg(target_os = "windows")]
fn windows_theme(apps_use_light_theme: u32) -> Option<SystemTheme> {
    match apps_use_light_theme {
        0 => Some(SystemTheme::Dark),
        1 => Some(SystemTheme::Light),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn detect_system_theme() -> Option<SystemTheme> {
    let output = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .ok()?;
    if output.status.success() && output.stdout.trim_ascii().eq_ignore_ascii_case(b"dark") {
        Some(SystemTheme::Dark)
    } else {
        Some(SystemTheme::Light)
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "windows",
    target_os = "macos"
)))]
fn detect_system_theme() -> Option<SystemTheme> {
    None
}

fn rgb(red: u8, green: u8, blue: u8) -> Color {
    Color { red, green, blue }
}

fn status(fg: Color, bg: Color, border: Color) -> StatusColors {
    StatusColors { fg, bg, border }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_mode_parses_only_supported_values() {
        assert_eq!(ThemeMode::parse("DARK").unwrap(), ThemeMode::Dark);
        assert_eq!(ThemeMode::parse("light").unwrap(), ThemeMode::Light);
        assert_eq!(ThemeMode::parse("auto").unwrap(), ThemeMode::Auto);
        assert!(ThemeMode::parse("solarized").is_err());
    }

    #[test]
    fn theme_mode_cycles_dark_light_auto() {
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.next(), ThemeMode::Auto);
        assert_eq!(ThemeMode::Auto.next(), ThemeMode::Dark);
    }

    #[test]
    fn explicit_theme_ignores_the_system_preference() {
        assert_eq!(
            ThemeMode::Light.resolve(Some(SystemTheme::Dark)),
            ThemeMode::Light
        );
        assert_eq!(
            ThemeMode::Dark.resolve(Some(SystemTheme::Light)),
            ThemeMode::Dark
        );
    }

    #[test]
    fn automatic_theme_uses_system_preference_and_defaults_dark() {
        assert_eq!(
            ThemeMode::Auto.resolve(Some(SystemTheme::Light)),
            ThemeMode::Light
        );
        assert_eq!(
            ThemeMode::Auto.resolve(Some(SystemTheme::Dark)),
            ThemeMode::Dark
        );
        assert_eq!(ThemeMode::Auto.resolve(None), ThemeMode::Dark);
    }

    #[test]
    fn terminal_palettes_match_the_specified_ansi_indices() {
        let dark = terminal_palette_dark();
        let light = terminal_palette_light();
        assert_eq!(dark.ansi_index(PaletteRole::Primary), Some(13));
        assert_eq!(dark.ansi_index(PaletteRole::Success), Some(10));
        assert_eq!(light.ansi_index(PaletteRole::Primary), Some(4));
        assert_eq!(light.ansi_index(PaletteRole::OnAccent), Some(15));
        assert_eq!(light.ansi_index(PaletteRole::Error), Some(1));
    }

    #[test]
    fn true_color_roles_use_semantic_theme_tokens() {
        let theme = Theme::from_mode(ThemeMode::Light);
        assert_eq!(theme.true_color(PaletteRole::Foreground), theme.fg);
        assert_eq!(theme.true_color(PaletteRole::Error), theme.error.fg);
        assert_eq!(theme.true_color(PaletteRole::Border), theme.border);
    }
}
