use crate::core::ui_mode::DetectedUiMode;
use crate::ui::{
    progress::ProgressManager,
    prompt::Prompt,
    theme::{PaletteRole, Theme, ThemeMode},
};
use console::Term;
use std::future::Future;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputFormat {
    Table,
    Json,
    Plain,
}

impl OutputFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "table" => Some(Self::Table),
            "json" => Some(Self::Json),
            "plain" => Some(Self::Plain),
            _ => None,
        }
    }

    fn default_for_terminal(is_tty: bool) -> Self {
        if is_tty { Self::Table } else { Self::Plain }
    }

    fn is_machine_readable(self) -> bool {
        matches!(self, Self::Json | Self::Plain)
    }
}

#[derive(Clone)]
pub struct Output {
    pub term: Term,
    pub color_enabled: bool,
    pub emoji_enabled: bool,
    pub color_forced: bool,
    pub format: OutputFormat,
    pub verbose: bool,
    pub ui_mode: DetectedUiMode,
    pub theme: Theme,
    interactive: bool,
    json_events: Arc<Mutex<Vec<serde_json::Value>>>,
}

impl Output {
    pub fn new(terminal_color: String, emoji_requested: bool) -> Self {
        Self::with_ui_mode(terminal_color, emoji_requested, DetectedUiMode::Tui)
    }

    pub fn with_ui_mode(
        terminal_color: String,
        emoji_requested: bool,
        ui_mode: DetectedUiMode,
    ) -> Self {
        Self::with_verbose_and_ui_mode(terminal_color, emoji_requested, false, ui_mode)
    }

    pub fn with_verbose_and_ui_mode(
        terminal_color: String,
        emoji_requested: bool,
        verbose: bool,
        ui_mode: DetectedUiMode,
    ) -> Self {
        Self::with_color_override(&terminal_color, None, emoji_requested, verbose, ui_mode)
    }

    pub fn with_color_override(
        configured_color: &str,
        cli_color: Option<&str>,
        emoji_requested: bool,
        verbose: bool,
        ui_mode: DetectedUiMode,
    ) -> Self {
        Self::with_color_override_and_theme(
            configured_color,
            cli_color,
            emoji_requested,
            verbose,
            ui_mode,
            Theme::from_mode(ThemeMode::Dark),
        )
    }

    pub fn with_color_override_and_theme(
        configured_color: &str,
        cli_color: Option<&str>,
        emoji_requested: bool,
        verbose: bool,
        ui_mode: DetectedUiMode,
        theme: Theme,
    ) -> Self {
        let term = Term::stdout();
        let no_color = std::env::var("NO_COLOR").is_ok_and(|value| !value.is_empty());
        let dumb_terminal = std::env::var("TERM").is_ok_and(|value| value == "dumb");
        let is_tty = term.is_term();
        let env_color = std::env::var("PKMGR_COLOR")
            .ok()
            .filter(|value| !value.is_empty());
        let selected_color = cli_color
            .or(env_color.as_deref())
            .unwrap_or(configured_color);
        let force_color = cli_color.and_then(parse_color_override);
        if cli_color.is_none()
            && !selected_color.trim().is_empty()
            && !selected_color.trim().eq_ignore_ascii_case("auto")
            && parse_color_override(selected_color).is_none()
        {
            log::warn!(
                target: crate::core::logging::event_ids::CONFIG_COLOR_INVALID,
                "Ignoring unrecognized color setting"
            );
        }
        let configured_color = if cli_color.is_some() {
            None
        } else {
            parse_color_override(selected_color)
        };
        let color_enabled = color_enabled(
            force_color,
            configured_color,
            is_tty,
            term.features().colors_supported(),
            dumb_terminal,
            no_color,
        );
        let emoji_enabled = emoji_enabled(
            emoji_requested,
            force_color,
            configured_color,
            is_tty,
            dumb_terminal,
            no_color,
        );
        let interactive = is_tty && !dumb_terminal;

        Self {
            term,
            color_enabled,
            emoji_enabled,
            color_forced: force_color == Some(true),
            format: OutputFormat::default_for_terminal(is_tty),
            verbose,
            ui_mode,
            theme,
            interactive,
            json_events: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn with_verbose(terminal_color: String, emoji_requested: bool, verbose: bool) -> Self {
        Self::with_verbose_and_ui_mode(
            terminal_color,
            emoji_requested,
            verbose,
            DetectedUiMode::Tui,
        )
    }

    pub fn prompt(&self) -> Prompt {
        Prompt::with_theme(
            self.emoji_enabled,
            self.ui_mode,
            self.theme.clone(),
            self.color_enabled,
        )
    }

    pub fn with_format(mut self, format: OutputFormat) -> Self {
        self.format = format;
        if format.is_machine_readable() {
            self.color_enabled = false;
            self.emoji_enabled = false;
            self.interactive = false;
        }
        self
    }

    pub fn format_size(&self, bytes: u64) -> String {
        if self.format == OutputFormat::Table {
            crate::format::size(bytes)
        } else {
            bytes.to_string()
        }
    }

    pub fn format_count(&self, value: u64) -> String {
        if self.format == OutputFormat::Table {
            crate::format::count(value)
        } else {
            value.to_string()
        }
    }

    pub fn format_quantity(&self, value: u64, unit_key: &str) -> String {
        if self.format == OutputFormat::Table {
            crate::format::quantity(value, unit_key)
        } else {
            value.to_string()
        }
    }

    pub fn format_duration(&self, value: std::time::Duration) -> String {
        if self.format == OutputFormat::Table {
            crate::format::duration(value)
        } else {
            value.as_secs().to_string()
        }
    }

    pub fn format_duration_range(
        &self,
        start: std::time::Duration,
        end: std::time::Duration,
    ) -> String {
        if self.format == OutputFormat::Table {
            crate::format::duration_range(start, end)
        } else {
            format!("{}–{}", start.as_secs(), end.as_secs())
        }
    }

    pub fn format_rate(&self, bytes_per_second: f64) -> String {
        let bytes_per_second = bytes_per_second.max(0.0).round() as u64;
        if self.format == OutputFormat::Table {
            crate::common::i18n::text_with(
                "format.rate_per_second",
                &[("size", &self.format_size(bytes_per_second))],
            )
        } else {
            format!("{bytes_per_second} bytes per second")
        }
    }

    pub fn progress_manager(&self) -> ProgressManager {
        ProgressManager::new(
            self.color_enabled,
            self.emoji_enabled,
            self.interactive && !self.format.is_machine_readable(),
        )
    }

    pub fn progress_bar_enabled(&self) -> bool {
        self.interactive && self.format == OutputFormat::Table
    }

    pub async fn with_spinner<T, E, F>(&self, message: &str, operation: F) -> Result<T, E>
    where
        F: Future<Output = Result<T, E>>,
    {
        let spinner_enabled = self.interactive && self.format == OutputFormat::Table;
        let spinner = if spinner_enabled {
            Some(self.progress_manager().create_spinner(message))
        } else {
            self.progress(message);
            None
        };
        let result = operation.await;
        if let Some(spinner) = spinner {
            spinner.finish_and_clear();
        }
        result
    }

    pub fn with_spinner_sync<T, E, F>(&self, message: &str, operation: F) -> Result<T, E>
    where
        F: FnOnce() -> Result<T, E>,
    {
        let spinner_enabled = self.interactive && self.format == OutputFormat::Table;
        let spinner = if spinner_enabled {
            Some(self.progress_manager().create_spinner(message))
        } else {
            self.progress(message);
            None
        };
        let result = operation();
        if let Some(spinner) = spinner {
            spinner.finish_and_clear();
        }
        result
    }

    pub fn print_json(&self, value: &serde_json::Value) -> io::Result<()> {
        if self.format == OutputFormat::Json {
            self.record_event(serde_json::json!({"type": "data", "value": value}))?;
            return Ok(());
        }
        let stdout = io::stdout();
        let mut stdout = stdout.lock();
        serde_json::to_writer(&mut stdout, value)?;
        writeln!(stdout)
    }

    pub fn finish(&self) -> io::Result<()> {
        if self.format != OutputFormat::Json {
            return Ok(());
        }
        let value = self.json_document()?;
        let stdout = io::stdout();
        let mut stdout = stdout.lock();
        serde_json::to_writer(&mut stdout, &value)?;
        writeln!(stdout)
    }

    fn json_document(&self) -> io::Result<serde_json::Value> {
        let events = self
            .json_events
            .lock()
            .map_err(|_| io::Error::other("JSON output event lock was poisoned"))?
            .clone();
        if let [event] = events.as_slice()
            && event["type"] == "data"
        {
            return Ok(event["value"].clone());
        }
        Ok(serde_json::json!({"events": events}))
    }

    fn record_message(&self, kind: &str, message: &str) {
        let _ = self.record_event(serde_json::json!({"type": kind, "message": message}));
    }

    fn record_event(&self, event: serde_json::Value) -> io::Result<()> {
        self.json_events
            .lock()
            .map_err(|_| io::Error::other("JSON output event lock was poisoned"))?
            .push(event);
        Ok(())
    }

    pub fn success(&self, message: &str) {
        let message = normalize_message(message);
        log::info!(target: crate::core::logging::event_ids::UI_OUTPUT_SUCCESS, "{message}");
        if self.format == OutputFormat::Json {
            self.record_message("success", &message);
        } else if self.format == OutputFormat::Plain {
            eprintln!("success: {message}");
        } else if self.color_enabled {
            let prefix = if self.emoji_enabled { "✅" } else { "OK:" };
            println!(
                "{} {}",
                prefix,
                self.styled(&message, PaletteRole::Success, false, false, false, false)
            );
        } else {
            let prefix = if self.emoji_enabled { "✅" } else { "OK:" };
            println!("{} {}", prefix, message);
        }
    }

    pub fn error(&self, message: &str) {
        let message = normalize_message(message);
        log::error!(target: crate::core::logging::event_ids::UI_OUTPUT_ERROR, "{message}");
        let color_enabled = self.stderr_color_enabled();
        if self.format == OutputFormat::Json {
            self.record_message("error", &message);
        } else if self.format == OutputFormat::Plain {
            eprintln!("error: {message}");
        } else if color_enabled {
            let prefix = if self.emoji_enabled { "❌" } else { "ERROR:" };
            eprintln!(
                "{} {}",
                prefix,
                self.styled(&message, PaletteRole::Error, false, false, true, true)
            );
        } else {
            let prefix = if self.emoji_enabled { "❌" } else { "ERROR:" };
            eprintln!("{} {}", prefix, message);
        }
    }

    pub fn warn(&self, message: &str) {
        let message = normalize_message(message);
        log::warn!(target: crate::core::logging::event_ids::UI_OUTPUT_WARNING, "{message}");
        let color_enabled = self.stderr_color_enabled();
        if self.format == OutputFormat::Json {
            self.record_message("warning", &message);
        } else if self.format == OutputFormat::Plain {
            eprintln!("warning: {message}");
        } else if color_enabled {
            let prefix = if self.emoji_enabled {
                "⚠️"
            } else {
                "WARN:"
            };
            eprintln!(
                "{} {}",
                prefix,
                self.styled(&message, PaletteRole::Warning, false, false, true, true)
            );
        } else {
            let prefix = if self.emoji_enabled {
                "⚠️"
            } else {
                "WARN:"
            };
            eprintln!("{} {}", prefix, message);
        }
    }

    pub fn info(&self, message: &str) {
        let message = normalize_message(message);
        log::info!(target: crate::core::logging::event_ids::UI_OUTPUT_INFO, "{message}");
        if self.format == OutputFormat::Json {
            self.record_message("info", &message);
        } else if self.format == OutputFormat::Plain {
            eprintln!("info: {message}");
        } else if self.color_enabled {
            let prefix = if self.emoji_enabled {
                "ℹ️"
            } else {
                "INFO:"
            };
            println!(
                "{} {}",
                prefix,
                self.styled(&message, PaletteRole::Info, false, false, false, false)
            );
        } else {
            let prefix = if self.emoji_enabled {
                "ℹ️"
            } else {
                "INFO:"
            };
            println!("{} {}", prefix, message);
        }
    }

    pub fn progress(&self, message: &str) {
        let message = normalize_message(message);
        if self.format == OutputFormat::Json {
            self.record_message("progress", &message);
            return;
        }
        if self.format == OutputFormat::Plain {
            eprintln!("progress: {message}");
            return;
        }
        let prefix = if self.emoji_enabled { "⏳" } else { "..." };
        if self.color_enabled {
            println!(
                "{} {}",
                prefix,
                self.styled(&message, PaletteRole::Primary, false, false, false, false)
            );
        } else {
            println!("{} {}", prefix, message);
        }
    }

    pub fn step(&self, message: &str) {
        let message = normalize_message(message);
        if self.format == OutputFormat::Json {
            self.record_message("step", &message);
            return;
        }
        if self.format == OutputFormat::Plain {
            eprintln!("step: {message}");
            return;
        }
        let prefix = if self.emoji_enabled { "🔄" } else { "->" };
        if self.color_enabled {
            println!(
                "{} {}",
                prefix,
                self.styled(&message, PaletteRole::Primary, false, false, false, false)
            );
        } else {
            println!("{} {}", prefix, message);
        }
    }

    pub fn print(&self, message: &str) {
        let message = normalize_message(message);
        if self.format == OutputFormat::Json {
            self.record_message("text", &message);
        } else {
            println!("{message}");
        }
    }

    pub fn print_header(&self, title: &str) {
        let title = normalize_message(title);
        if self.format == OutputFormat::Json {
            self.record_message("heading", &title);
            return;
        }
        if self.format == OutputFormat::Plain {
            eprintln!("{title}");
            return;
        }
        if self.color_enabled {
            println!(
                "\n{}",
                self.styled(&title, PaletteRole::Primary, true, true, false, false)
            );
        } else {
            println!("\n{}", title);
            println!("{}", "=".repeat(title.len()));
        }
    }

    pub fn print_section(&self, title: &str) {
        let title = normalize_message(title);
        if self.format == OutputFormat::Json {
            self.record_message("section", &title);
            return;
        }
        if self.format == OutputFormat::Plain {
            eprintln!("{title}");
            return;
        }
        if self.color_enabled {
            println!(
                "\n{}",
                self.styled(&title, PaletteRole::Primary, true, false, false, false)
            );
        } else {
            println!("\n{}", title);
            println!("{}", "-".repeat(title.len()));
        }
    }

    pub fn print_table(&self, headers: &[&str], rows: &[Vec<String>]) {
        if self.format == OutputFormat::Json {
            let records: Vec<serde_json::Map<String, serde_json::Value>> = rows
                .iter()
                .map(|row| {
                    headers
                        .iter()
                        .zip(row)
                        .map(|(header, value)| {
                            (header.to_string(), serde_json::Value::String(value.clone()))
                        })
                        .collect()
                })
                .collect();
            let _ = self.print_json(&serde_json::Value::Array(
                records.into_iter().map(serde_json::Value::Object).collect(),
            ));
            return;
        }

        if self.format == OutputFormat::Plain {
            if !headers.is_empty() {
                println!(
                    "{}",
                    headers
                        .iter()
                        .map(|value| normalize_message(value))
                        .collect::<Vec<_>>()
                        .join("\t")
                );
            }
            for row in rows {
                println!(
                    "{}",
                    row.iter()
                        .map(|value| normalize_message(value))
                        .collect::<Vec<_>>()
                        .join("\t")
                );
            }
            return;
        }

        if rows.is_empty() || headers.is_empty() {
            return;
        }

        // Calculate column widths
        let headers: Vec<String> = headers.iter().map(|h| normalize_message(h)).collect();
        let rows: Vec<Vec<String>> = rows
            .iter()
            .map(|row| row.iter().map(|cell| normalize_message(cell)).collect())
            .collect();
        let mut widths: Vec<usize> = headers.iter().map(String::len).collect();
        for row in &rows {
            for (i, cell) in row.iter().enumerate() {
                if i < widths.len() {
                    widths[i] = widths[i].max(cell.len());
                }
            }
        }

        let border = if self.color_enabled {
            TableBorder::Unicode
        } else {
            TableBorder::Ascii
        };

        print!("{}", border.top_left());
        for (i, width) in widths.iter().enumerate() {
            print!("{}", border.horizontal().repeat(width + 2));
            if i < widths.len() - 1 {
                print!("{}", border.top_join());
            }
        }
        println!("{}", border.top_right());

        print!("{}", border.vertical());
        for (i, (header, width)) in headers.iter().zip(widths.iter()).enumerate() {
            if self.color_enabled {
                print!(
                    " {} ",
                    self.styled(
                        &format!("{:width$}", header, width = width),
                        PaletteRole::Primary,
                        true,
                        false,
                        false,
                        false
                    )
                );
            } else {
                print!(" {:width$} ", header, width = width);
            }
            if i < headers.len() - 1 {
                print!("{}", border.vertical());
            }
        }
        println!("{}", border.vertical());

        print!("{}", border.left_join());
        for (i, width) in widths.iter().enumerate() {
            print!("{}", border.horizontal().repeat(width + 2));
            if i < widths.len() - 1 {
                print!("{}", border.middle_join());
            }
        }
        println!("{}", border.right_join());

        for row in &rows {
            print!("{}", border.vertical());
            for (i, (cell, width)) in row.iter().zip(widths.iter()).enumerate() {
                print!(" {:width$} ", cell, width = width);
                if i < row.len() - 1 {
                    print!("{}", border.vertical());
                }
            }
            println!("{}", border.vertical());
        }

        print!("{}", border.bottom_left());
        for (i, width) in widths.iter().enumerate() {
            print!("{}", border.horizontal().repeat(width + 2));
            if i < widths.len() - 1 {
                print!("{}", border.bottom_join());
            }
        }
        println!("{}", border.bottom_right());
    }

    pub fn print_list(&self, items: &[String]) {
        if self.format == OutputFormat::Json {
            let _ = self.print_json(&serde_json::Value::Array(
                items
                    .iter()
                    .cloned()
                    .map(serde_json::Value::String)
                    .collect(),
            ));
            return;
        }

        for item in items {
            let item = normalize_message(item);
            if self.format == OutputFormat::Plain {
                println!("{item}");
                continue;
            }
            let bullet = if self.emoji_enabled { "📦" } else { "-" };
            println!("  {} {}", bullet, item);
        }
    }

    pub fn clear_line(&self) {
        if !self.is_tty() || self.format != OutputFormat::Table {
            return;
        }
        print!("\r\x1B[2K");
        let _ = io::stdout().flush();
    }

    pub fn is_tty(&self) -> bool {
        self.term.is_term()
    }

    pub fn supports_interactive_ui(&self) -> bool {
        self.interactive && self.format == OutputFormat::Table
    }

    pub fn width(&self) -> u16 {
        self.term.size().1
    }

    pub fn height(&self) -> u16 {
        self.term.size().0
    }

    // Progress indicators for different operations
    pub fn download_start(&self, name: &str, size: Option<u64>) {
        if let Some(size) = size {
            self.progress(&crate::common::i18n::text_with(
                "ui.progress.download_start_size",
                &[("name", name), ("size", &crate::format::size(size))],
            ));
        } else {
            self.progress(&crate::common::i18n::text_with(
                "ui.progress.download_start",
                &[("name", name)],
            ));
        }
    }

    pub fn install_start(&self, package: &str) {
        self.progress(&crate::common::i18n::text_with(
            "ui.progress.install_start",
            &[("package", package)],
        ));
    }

    pub fn remove_start(&self, package: &str) {
        self.progress(&crate::common::i18n::text_with(
            "ui.progress.remove_start",
            &[("package", package)],
        ));
    }

    pub fn update_start(&self, package: &str) {
        self.progress(&crate::common::i18n::text_with(
            "ui.progress.update_start",
            &[("package", package)],
        ));
    }

    pub fn build_start(&self, package: &str) {
        self.progress(&crate::common::i18n::text_with(
            "ui.progress.build_start",
            &[("package", package)],
        ));
    }

    pub fn verify_start(&self, item: &str) {
        self.progress(&crate::common::i18n::text_with(
            "ui.progress.verify_start",
            &[("item", item)],
        ));
    }

    pub fn cleanup_start(&self) {
        self.progress(&crate::common::i18n::text("ui.progress.cleanup"));
    }

    // Alias for print_section to match usage in code
    pub fn section(&self, title: &str) {
        self.print_section(title);
    }

    pub fn debug(&self, message: &str) {
        if self.verbose {
            let message = normalize_message(message);
            if self.format.is_machine_readable() {
                eprintln!("debug: {message}");
            } else if self.color_enabled {
                println!(
                    "DEBUG: {}",
                    self.styled(&message, PaletteRole::Muted, false, false, true, false)
                );
            } else {
                println!("DEBUG: {message}");
            }
        }
    }

    fn styled(
        &self,
        message: &str,
        role: PaletteRole,
        bold: bool,
        underline: bool,
        dim: bool,
        stderr: bool,
    ) -> String {
        let enabled = if stderr {
            self.stderr_color_enabled()
        } else {
            self.color_enabled && self.format == OutputFormat::Table
        };
        if !enabled {
            return message.to_owned();
        }

        let mut attributes = Vec::new();
        if bold {
            attributes.push("1".to_owned());
        }
        if underline {
            attributes.push("4".to_owned());
        }
        if dim {
            attributes.push("2".to_owned());
        }

        let color = self.theme.true_color(role);
        let true_color = self.ui_mode == DetectedUiMode::Tui
            && std::env::var("COLORTERM").is_ok_and(|value| {
                value.eq_ignore_ascii_case("truecolor") || value.eq_ignore_ascii_case("24bit")
            });
        if true_color {
            attributes.push(format!("38;2;{};{};{}", color.red, color.green, color.blue));
        } else if let Some(index) = self.theme.terminal_palette.ansi_index(role) {
            let code = if index < 8 {
                30 + index
            } else {
                90 + index - 8
            };
            attributes.push(code.to_string());
        } else {
            return message.to_owned();
        }

        format!("\x1b[{}m{}\x1b[0m", attributes.join(";"), message)
    }

    fn stderr_color_enabled(&self) -> bool {
        self.color_enabled
            && (self.color_forced || Term::stderr().is_term())
            && self.format == OutputFormat::Table
    }
}

fn color_enabled(
    force_color: Option<bool>,
    configured_color: Option<bool>,
    is_tty: bool,
    supports_color: bool,
    dumb_terminal: bool,
    no_color: bool,
) -> bool {
    if no_color {
        return false;
    }
    if force_color == Some(false) {
        return false;
    }
    if dumb_terminal {
        return force_color == Some(true);
    }
    if let Some(force_color) = force_color {
        return force_color;
    }
    if let Some(configured_color) = configured_color {
        return configured_color;
    }
    is_tty && supports_color
}

fn emoji_enabled(
    requested: bool,
    force_color: Option<bool>,
    configured_color: Option<bool>,
    is_tty: bool,
    dumb_terminal: bool,
    no_color: bool,
) -> bool {
    requested
        && is_tty
        && !dumb_terminal
        && !no_color
        && force_color != Some(false)
        && configured_color != Some(false)
}

fn parse_color_override(value: &str) -> Option<bool> {
    crate::core::boolean::parse(value)
}

#[derive(Clone, Copy)]
enum TableBorder {
    Ascii,
    Unicode,
}

impl TableBorder {
    fn top_left(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┏",
        }
    }

    fn top_right(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┓",
        }
    }

    fn top_join(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┳",
        }
    }

    fn left_join(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┣",
        }
    }

    fn middle_join(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "╋",
        }
    }

    fn right_join(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┫",
        }
    }

    fn bottom_left(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┗",
        }
    }

    fn bottom_join(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┻",
        }
    }

    fn bottom_right(self) -> &'static str {
        match self {
            Self::Ascii => "+",
            Self::Unicode => "┛",
        }
    }

    fn vertical(self) -> &'static str {
        match self {
            Self::Ascii => "|",
            Self::Unicode => "┃",
        }
    }

    fn horizontal(self) -> &'static str {
        match self {
            Self::Ascii => "-",
            Self::Unicode => "━",
        }
    }
}

fn normalize_message(message: &str) -> String {
    let mut normalized = String::with_capacity(message.len());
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
                        if code == '\u{7}' {
                            break;
                        }
                        if code == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {}
                None => {}
            }
            continue;
        }

        if is_emoji_component(character) {
            continue;
        }
        normalized.push(character);
    }

    normalized
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn is_emoji_component(character: char) -> bool {
    matches!(
        character as u32,
        0x1F000..=0x1FAFF
            | 0x2300..=0x23FF
            | 0x2600..=0x27BF
            | 0x2B00..=0x2BFF
            | 0xFE0E..=0xFE0F
            | 0x200D
            | 0x20E3
    )
}

#[cfg(test)]
mod tests {
    use super::{Output, color_enabled, emoji_enabled};
    use crate::core::ui_mode::DetectedUiMode;
    use crate::ui::theme::{Theme, ThemeMode};
    use console::Term;
    use std::sync::{Arc, Mutex};

    #[test]
    fn output_methods_cover_plain_and_styled_terminal_paths() {
        let plain = Output {
            term: Term::stdout(),
            color_enabled: false,
            emoji_enabled: false,
            color_forced: false,
            format: super::OutputFormat::Plain,
            verbose: false,
            ui_mode: DetectedUiMode::Cli,
            theme: Theme::from_mode(ThemeMode::Dark),
            interactive: false,
            json_events: Arc::new(Mutex::new(Vec::new())),
        };
        plain.success("done");
        plain.error("failed");
        plain.warn("careful");
        plain.info("status");
        plain.progress("working");
        plain.step("next");
        plain.print("text");
        plain.print_header("Header");
        plain.print_section("Section");
        plain.print_table(&["Name", "Version"], &[vec!["pkg".into(), "1".into()]]);
        plain.print_table(&["Name"], &[vec!["pkg".into(), "extra".into()]]);
        plain.print_table(&["Name"], &[]);
        plain.print_list(&["pkg".into()]);
        plain.clear_line();
        plain.download_start("archive", Some(42));
        plain.download_start("archive", None);
        plain.install_start("pkg");
        plain.remove_start("pkg");
        plain.update_start("pkg");
        plain.build_start("pkg");
        plain.verify_start("archive");
        plain.cleanup_start();
        plain.section("Alias");
        plain.debug("hidden");
        assert_eq!(plain.is_tty(), plain.term.is_term());
        assert_eq!(plain.width(), plain.term.size().1);
        assert_eq!(plain.height(), plain.term.size().0);
        let _ = plain.prompt();

        let styled = Output {
            term: Term::stdout(),
            color_enabled: true,
            emoji_enabled: true,
            color_forced: true,
            format: super::OutputFormat::Table,
            verbose: true,
            ui_mode: DetectedUiMode::Tui,
            theme: Theme::from_mode(ThemeMode::Dark),
            interactive: true,
            json_events: Arc::new(Mutex::new(Vec::new())),
        };
        styled.success("done");
        styled.error("failed");
        styled.warn("careful");
        styled.info("status");
        styled.progress("working");
        styled.step("next");
        styled.print_header("Header");
        styled.print_section("Section");
        styled.print_table(&["Name", "Version"], &[vec!["pkg".into(), "1".into()]]);
        styled.print_list(&["pkg".into()]);
        styled.debug("visible");
        let _ = styled.prompt();
    }

    #[test]
    fn color_policy_respects_tty_and_dumb_terminal() {
        assert!(!color_enabled(None, None, false, true, false, false));
        assert!(!color_enabled(None, None, true, true, true, false));
        assert!(!color_enabled(None, Some(true), true, true, true, false));
        assert!(color_enabled(Some(true), None, false, false, true, false));
    }

    #[test]
    fn no_color_always_disables_color_and_emoji() {
        assert!(!color_enabled(
            Some(true),
            Some(true),
            true,
            true,
            false,
            true
        ));
        assert!(!emoji_enabled(
            true,
            Some(true),
            Some(true),
            true,
            false,
            true
        ));
    }

    #[test]
    fn color_force_does_not_force_emoji() {
        assert!(color_enabled(Some(true), None, false, false, false, false));
        assert!(!emoji_enabled(true, Some(true), None, false, false, false));
    }

    #[test]
    fn output_formats_parse_and_select_terminal_default() {
        assert_eq!(
            super::OutputFormat::parse("table"),
            Some(super::OutputFormat::Table)
        );
        assert_eq!(
            super::OutputFormat::parse("json"),
            Some(super::OutputFormat::Json)
        );
        assert_eq!(
            super::OutputFormat::parse("plain"),
            Some(super::OutputFormat::Plain)
        );
        assert_eq!(super::OutputFormat::parse("xml"), None);
        assert_eq!(
            super::OutputFormat::default_for_terminal(true),
            super::OutputFormat::Table
        );
        assert_eq!(
            super::OutputFormat::default_for_terminal(false),
            super::OutputFormat::Plain
        );
    }

    #[test]
    fn size_formatting_uses_human_units_only_for_table_output() {
        let table = Output::new("never".into(), false).with_format(super::OutputFormat::Table);
        assert_eq!(
            table.format_size(2 * 1024 * 1024 + 512 * 1024),
            "2.5 megabytes"
        );

        for format in [super::OutputFormat::Plain, super::OutputFormat::Json] {
            let output = Output::new("never".into(), false).with_format(format);
            assert_eq!(output.format_size(2_621_440), "2621440");
            assert_eq!(output.format_count(12_847), "12847");
        }
        assert_eq!(table.format_count(12_847), crate::format::count(12_847));
        assert_eq!(table.format_quantity(2, "format.days_other"), "2 days");
        assert_eq!(
            table.format_duration(std::time::Duration::from_secs(60)),
            "1 minute"
        );
        assert_eq!(
            table.format_duration_range(
                std::time::Duration::from_secs(3_600),
                std::time::Duration::from_secs(86_400)
            ),
            "1 hour–1 day"
        );
        assert_eq!(table.format_rate(2_048.0), "2 kilobytes per second");
        let plain = Output::new("never".into(), false).with_format(super::OutputFormat::Plain);
        assert_eq!(
            plain.format_duration(std::time::Duration::from_secs(60)),
            "60"
        );
        assert_eq!(
            plain.format_duration_range(
                std::time::Duration::from_secs(3_600),
                std::time::Duration::from_secs(86_400)
            ),
            "3600–86400"
        );
        assert_eq!(plain.format_rate(2_048.0), "2048 bytes per second");
        assert_eq!(plain.format_quantity(2, "format.days_other"), "2");
    }

    #[test]
    fn no_color_option_disables_emoji_as_well_as_color() {
        assert!(!color_enabled(Some(false), None, true, true, false, false));
        assert!(!emoji_enabled(true, Some(false), None, true, false, false));
    }

    #[test]
    fn output_format_suppresses_terminal_decoration_for_data_formats() {
        let output = Output::new("on".into(), true).with_format(super::OutputFormat::Json);
        assert!(!output.color_enabled);
        assert!(!output.emoji_enabled);
        assert_eq!(output.format, super::OutputFormat::Json);
    }

    #[tokio::test]
    async fn spinner_wrapper_returns_the_operation_result() {
        let output = Output::new("never".into(), false).with_format(super::OutputFormat::Plain);
        let value = output
            .with_spinner("Working", std::future::ready(Ok::<_, std::io::Error>(42)))
            .await
            .expect("operation succeeds");
        assert_eq!(value, 42);

        let error = output
            .with_spinner(
                "Working",
                std::future::ready(Err::<(), _>(std::io::Error::other("failure"))),
            )
            .await
            .expect_err("operation failure propagates");
        assert_eq!(error.to_string(), "failure");
    }

    #[test]
    fn synchronous_spinner_wrapper_returns_the_operation_result() {
        let output = Output::new("never".into(), false).with_format(super::OutputFormat::Plain);
        let value = output
            .with_spinner_sync("Working", || Ok::<_, std::io::Error>(42))
            .expect("operation succeeds");
        assert_eq!(value, 42);

        let error = output
            .with_spinner_sync("Working", || Err::<(), _>(std::io::Error::other("failure")))
            .expect_err("operation failure propagates");
        assert_eq!(error.to_string(), "failure");
    }

    #[test]
    fn json_output_collects_text_and_data_into_one_document() {
        let output = Output::new("never".into(), false).with_format(super::OutputFormat::Json);
        output.print("3.12.1");
        output.print("3.13.0");
        let document = output.json_document().expect("valid JSON document");
        assert_eq!(document["events"].as_array().unwrap().len(), 2);
        assert_eq!(document["events"][0]["message"], "3.12.1");

        let data = Output::new("never".into(), false).with_format(super::OutputFormat::Json);
        data.print_json(&serde_json::json!(["one", "two"]))
            .expect("record JSON data");
        assert_eq!(
            data.json_document().unwrap(),
            serde_json::json!(["one", "two"])
        );
    }

    #[test]
    fn message_normalizer_removes_ansi_and_emoji() {
        assert_eq!(super::normalize_message("\u{1b}[31mBad 📦\u{1b}[0m"), "Bad");
    }
}
