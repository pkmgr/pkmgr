use anyhow::{Context, Result};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEventKind},
    execute, queue,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use dialoguer::Select;
use std::io::{self, IsTerminal, Write};

use crate::common::i18n::{text, text_with};
use crate::core::build_info;
use crate::ui::output::Output;

const LICENSES: &str = include_str!("../../LICENSE.md");

pub fn execute_about(output: &Output) -> Result<()> {
    let tui_available = io::stdin().is_terminal()
        && output.supports_interactive_ui()
        && output.color_enabled
        && terminal::size().is_ok();
    if tui_available && output.ui_mode == crate::core::ui_mode::DetectedUiMode::Tui {
        let choices = [
            text("commands.about.menu.about"),
            text("commands.about.menu.licenses"),
            text("commands.about.menu.quit"),
        ];
        let selected = Select::new()
            .with_prompt(text("commands.about.menu.prompt"))
            .items(&choices)
            .default(0)
            .interact()
            .with_context(|| text("commands.about.menu.selection_failed"))?;
        match selected {
            0 => print_about(output),
            1 => show_licenses()?,
            _ => {}
        }
    } else {
        print_about(output);
    }
    Ok(())
}

fn print_about(output: &Output) {
    output.print(&text("app.description"));
    output.print(&text_with(
        "commands.about.version",
        &[("version", build_info::VERSION)],
    ));
    output.print(&text_with(
        "commands.about.commit",
        &[("commit", build_info::COMMIT_ID)],
    ));
    output.print(&text_with(
        "commands.about.built",
        &[("date", &build_info::display_build_date())],
    ));
    if !build_info::OFFICIAL_SITE.is_empty() {
        output.print(&text_with(
            "commands.about.website",
            &[("url", build_info::OFFICIAL_SITE)],
        ));
    }
    output.print(&text("commands.about.license_hint"));
}

fn show_licenses() -> Result<()> {
    let mut screen = TerminalScreen::enter()?;
    let mut lines = Vec::new();
    let mut first_line = 0_usize;
    let mut wrapped_width = 0;

    loop {
        let (columns, rows) = terminal::size()?;
        let width = usize::from(columns).max(1);
        if wrapped_width != width {
            lines.clear();
            for line in LICENSES.lines() {
                lines.extend(wrap_license_line(line, width));
            }
            wrapped_width = width;
            first_line = 0;
        }
        let visible_rows = usize::from(rows.saturating_sub(2)).max(1);
        let max_first_line = lines.len().saturating_sub(visible_rows);
        first_line = first_line.min(max_first_line);

        queue!(screen.stdout, MoveTo(0, 0), Clear(ClearType::All))?;
        writeln!(
            screen.stdout,
            "{}",
            text_with(
                "commands.about.license_title",
                &[
                    ("version", build_info::VERSION),
                    ("commit", build_info::COMMIT_ID),
                    ("date", &build_info::display_build_date())
                ]
            ),
        )?;
        for line in lines.iter().skip(first_line).take(visible_rows) {
            writeln!(screen.stdout, "{line}")?;
        }
        queue!(screen.stdout, MoveTo(0, rows.saturating_sub(1)))?;
        write!(
            screen.stdout,
            "{}",
            crate::common::i18n::text("commands.about.license_navigation")
        )?;
        screen.stdout.flush()?;

        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Char('q') | KeyCode::Esc => break,
                KeyCode::Up => first_line = first_line.saturating_sub(1),
                KeyCode::Down => first_line = (first_line + 1).min(max_first_line),
                KeyCode::PageUp => first_line = first_line.saturating_sub(visible_rows),
                KeyCode::PageDown => first_line = (first_line + visible_rows).min(max_first_line),
                KeyCode::Home => first_line = 0,
                KeyCode::End => first_line = max_first_line,
                _ => {}
            },
            Event::Resize(_, _) => {}
            _ => {}
        }
    }
    Ok(())
}

fn wrap_license_line(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut wrapped = Vec::new();
    let mut current = String::new();
    let mut current_width = 0;

    for character in line.chars() {
        let character_width = console::measure_text_width(&character.to_string());
        if current_width + character_width > width && !current.is_empty() {
            wrapped.push(std::mem::take(&mut current));
            current_width = 0;
        }
        current.push(character);
        current_width += character_width;
    }

    if !current.is_empty() || line.is_empty() {
        wrapped.push(current);
    }
    wrapped
}

struct TerminalScreen {
    stdout: io::Stdout,
}

impl TerminalScreen {
    fn enter() -> Result<Self> {
        terminal::enable_raw_mode()?;
        let mut stdout = io::stdout();
        if let Err(error) = execute!(stdout, EnterAlternateScreen, Hide) {
            let _ = terminal::disable_raw_mode();
            return Err(error.into());
        }
        Ok(Self { stdout })
    }
}

impl Drop for TerminalScreen {
    fn drop(&mut self) {
        let _ = execute!(self.stdout, LeaveAlternateScreen, Show);
        let _ = terminal::disable_raw_mode();
    }
}

#[cfg(test)]
mod tests {
    use super::wrap_license_line;

    #[test]
    fn license_lines_wrap_without_losing_text() {
        let line = "A long license line with 全角 text";
        let wrapped = wrap_license_line(line, 8);

        assert!(wrapped.len() > 1);
        assert_eq!(wrapped.concat(), line);
        assert!(
            wrapped
                .iter()
                .all(|part| console::measure_text_width(part) <= 8)
        );
    }
}
