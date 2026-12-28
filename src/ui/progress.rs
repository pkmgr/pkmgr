use indicatif::{ProgressBar, ProgressStyle};
use std::time::Duration;

pub struct ProgressManager {
    color_enabled: bool,
    emoji_enabled: bool,
    interactive: bool,
}

impl ProgressManager {
    pub fn new(color_enabled: bool, emoji_enabled: bool, interactive: bool) -> Self {
        Self {
            color_enabled,
            emoji_enabled: emoji_enabled && interactive,
            interactive,
        }
    }

    pub fn create_download_bar(&self, size: u64, name: &str) -> ProgressBar {
        if size == 0 {
            return self.create_spinner(&crate::common::i18n::text_with(
                "ui.progress.downloading",
                &[("name", &clean_message(name))],
            ));
        }

        let pb = ProgressBar::new(size);

        let template = if self.color_enabled {
            "{spinner:.cyan} {msg:.90} [{bar:32.cyan/blue}] {percent:>3}%"
        } else {
            "{msg:.90} [{bar:32}] {percent:>3}%"
        };

        pb.set_style(
            ProgressStyle::default_bar()
                .template(template)
                .unwrap()
                .progress_chars(if self.color_enabled {
                    "█▓▒░ "
                } else {
                    "#>- "
                }),
        );

        pb.set_message(clean_message(name));
        self.configure(pb)
    }

    pub fn update_download_bar(
        &self,
        pb: &ProgressBar,
        name: &str,
        position: u64,
        total: u64,
        transferred: u64,
        started: std::time::Instant,
    ) {
        pb.set_message(clean_message(&Self::download_message(
            name,
            position,
            total,
            transferred,
            started,
        )));
        pb.set_position(position);
    }

    pub fn download_message(
        name: &str,
        position: u64,
        total: u64,
        transferred: u64,
        started: std::time::Instant,
    ) -> String {
        let elapsed = started.elapsed().as_secs_f64().max(0.001);
        let rate = transferred as f64 / elapsed;
        if total > 0 && rate > 0.0 {
            let remaining = total.saturating_sub(position) as f64 / rate;
            crate::common::i18n::text_with(
                "ui.progress.download_details",
                &[
                    ("name", name),
                    ("position", &crate::format::size(position)),
                    ("total", &crate::format::size(total)),
                    ("rate", &crate::format::size(rate.round() as u64)),
                    (
                        "remaining",
                        &crate::format::duration(Duration::from_secs_f64(
                            remaining.max(0.0).min(u64::MAX as f64 - 1.0),
                        )),
                    ),
                ],
            )
        } else {
            crate::common::i18n::text_with(
                "ui.progress.downloaded",
                &[("name", name), ("size", &crate::format::size(position))],
            )
        }
    }

    pub fn create_install_bar(&self, total: u64, title: &str) -> ProgressBar {
        let pb = ProgressBar::new(total);

        let template = if self.color_enabled {
            "{msg:.90} [{bar:32.green/blue}] {percent:>3}%"
        } else {
            "{msg:.90} [{bar:32}] {percent:>3}%"
        };

        pb.set_style(
            ProgressStyle::default_bar()
                .template(template)
                .unwrap()
                .progress_chars(if self.color_enabled {
                    "█▓▒░ "
                } else {
                    "#>- "
                }),
        );

        pb.set_message(clean_message(title));
        self.configure(pb)
    }

    pub fn create_usb_bar(&self, size: u64, iso_name: &str, device: &str) -> ProgressBar {
        let pb = ProgressBar::new(size);

        let label = crate::common::i18n::text("ui.progress.writing");
        let template = if self.color_enabled {
            format!("{label} {{msg:.90}} [{{bar:32.red/yellow}}] {{percent:>3}}%")
        } else {
            format!("{label} {{msg:.90}} [{{bar:32}}] {{percent:>3}}%")
        };

        pb.set_style(
            ProgressStyle::default_bar()
                .template(&template)
                .unwrap()
                .progress_chars(if self.color_enabled {
                    "█▓▒░ "
                } else {
                    "#>- "
                }),
        );

        pb.set_message(format!(
            "{} -> {}",
            clean_message(iso_name),
            clean_message(device)
        ));
        self.configure(pb)
    }

    pub fn create_spinner(&self, message: &str) -> ProgressBar {
        let pb = ProgressBar::new_spinner();

        let chars = if self.color_enabled {
            "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
        } else {
            "|/-\\"
        };

        let template = if self.color_enabled {
            "{spinner:.blue} {msg}"
        } else {
            "{spinner} {msg}"
        };
        pb.set_style(
            ProgressStyle::default_spinner()
                .tick_chars(chars)
                .template(template)
                .unwrap(),
        );

        pb.set_message(clean_message(message));
        if self.interactive {
            pb.enable_steady_tick(Duration::from_millis(100));
        }
        self.configure(pb)
    }

    pub fn create_multi_spinner(&self, message: &str) -> ProgressBar {
        let pb = ProgressBar::new_spinner();

        let template = if self.color_enabled {
            "{spinner:.green} {msg}"
        } else {
            "{spinner} {msg}"
        };

        pb.set_style(
            ProgressStyle::default_spinner()
                .tick_chars(if self.color_enabled {
                    "⣾⣽⣻⢿⡿⣟⣯⣷"
                } else {
                    "|/-\\"
                })
                .template(template)
                .unwrap(),
        );

        pb.set_message(clean_message(message));
        if self.interactive {
            pb.enable_steady_tick(Duration::from_millis(80));
        }
        self.configure(pb)
    }

    pub fn finish_with_message(&self, pb: &ProgressBar, message: &str) {
        let icon = if self.emoji_enabled { "✅" } else { "OK:" };
        pb.finish_with_message(format!("{} {}", icon, clean_message(message)));
    }

    pub fn finish_with_error(&self, pb: &ProgressBar, message: &str) {
        let icon = if self.emoji_enabled { "❌" } else { "ERROR:" };
        pb.finish_with_message(format!("{} {}", icon, clean_message(message)));
    }

    fn configure(&self, pb: ProgressBar) -> ProgressBar {
        if !self.interactive {
            pb.set_draw_target(indicatif::ProgressDrawTarget::hidden());
        }
        pb
    }
}

fn clean_message(message: &str) -> String {
    let mut output = String::with_capacity(message.len());
    let mut chars = message.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    for code in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&code) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(code) = chars.next() {
                        if code == '\u{7}' || (code == '\u{1b}' && chars.next() == Some('\\')) {
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            }
        } else if !matches!(character as u32, 0x1F000..=0x1FAFF | 0x2300..=0x23FF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0E..=0xFE0F | 0x200D | 0x20E3)
        {
            output.push(character);
        }
    }
    output.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use indicatif::ProgressDrawTarget;

    #[test]
    fn unknown_sized_download_uses_an_indeterminate_spinner() {
        let manager = ProgressManager::new(false, false, false);
        let progress = manager.create_download_bar(0, "update");

        assert_eq!(progress.length(), None);
    }

    #[test]
    fn download_progress_fallback_uses_human_readable_values() {
        let message =
            ProgressManager::download_message("package", 1024, 0, 1024, std::time::Instant::now());

        assert_eq!(message, "package: 1 kilobyte downloaded");
    }

    #[test]
    fn progress_widgets_support_plain_and_emoji_modes() {
        for emoji_enabled in [false, true] {
            let manager = ProgressManager::new(true, emoji_enabled, true);
            let bars = [
                manager.create_download_bar(100, "archive.tar.gz"),
                manager.create_install_bar(3, "install packages"),
                manager.create_usb_bar(1024, "image.iso", "/dev/example"),
                manager.create_spinner("checking"),
                manager.create_multi_spinner("working"),
            ];
            for bar in &bars {
                bar.set_draw_target(ProgressDrawTarget::hidden());
            }
            manager.finish_with_message(&bars[0], "download complete");
            manager.finish_with_error(&bars[1], "install failed");
            for bar in bars {
                bar.finish_and_clear();
            }
        }
    }
}
