use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

use crate::doctor::{CheckCategory, Finding, HealthReport, Severity};
use crate::ui::output::Output;

pub struct ReportFormatter {
    output: Output,
}

impl ReportFormatter {
    pub fn new(output: Output) -> Self {
        Self { output }
    }

    /// Display health report
    pub fn display(&self, report: &HealthReport) {
        // Header
        self.display_header(report);

        // Summary
        self.display_summary(report);

        // System Info
        self.display_system_info(report);

        // Findings by category
        self.display_findings(report);

        // Recommendations
        self.display_recommendations(report);

        // Footer
        self.display_footer(report);
    }

    /// Display report header
    fn display_header(&self, report: &HealthReport) {
        let status = report.overall_status();
        let emoji = status.emoji();
        let title = match status {
            Severity::Ok => "System Health: Excellent",
            Severity::Info => "System Health: Good",
            Severity::Warning => "System Health: Fair",
            Severity::Error => "System Health: Poor",
            Severity::Critical => "System Health: Critical",
        };

        self.output.section(&crate::common::i18n::text_with(
            "domain.doctors.report.health_heading",
            &[("emoji", emoji), ("title", title)],
        ));
    }

    /// Display summary statistics
    fn display_summary(&self, report: &HealthReport) {
        self.output.info(&crate::common::i18n::text(
            "domain.doctors.report.health.check.summary",
        ));
        self.output.info(&crate::common::i18n::plural(
            "domain.doctors.report.total.checks",
            report.stats.total() as f64,
            &[],
        ));

        if report.stats.ok_count > 0 {
            self.output.info(&crate::common::i18n::plural(
                "domain.doctors.report.passed",
                report.stats.ok_count as f64,
                &[("emoji", Severity::Ok.emoji())],
            ));
        }

        if report.stats.info_count > 0 {
            self.output.info(&crate::common::i18n::plural(
                "domain.doctors.report.informational",
                report.stats.info_count as f64,
                &[("emoji", Severity::Info.emoji())],
            ));
        }

        if report.stats.warning_count > 0 {
            self.output.warn(&crate::common::i18n::plural(
                "domain.doctors.report.warnings",
                report.stats.warning_count as f64,
                &[("emoji", Severity::Warning.emoji())],
            ));
        }

        if report.stats.error_count > 0 {
            self.output.error(&crate::common::i18n::plural(
                "domain.doctors.report.errors",
                report.stats.error_count as f64,
                &[("emoji", Severity::Error.emoji())],
            ));
        }

        if report.stats.critical_count > 0 {
            self.output.error(&crate::common::i18n::plural(
                "domain.doctors.report.critical",
                report.stats.critical_count as f64,
                &[("emoji", Severity::Critical.emoji())],
            ));
        }

        if report.stats.fixable_count > 0 {
            self.output.info(&crate::common::i18n::plural(
                "domain.doctors.report.auto.fixable",
                report.stats.fixable_count as f64,
                &[],
            ));
        }
    }

    /// Display system information
    fn display_system_info(&self, report: &HealthReport) {
        self.output.section(&crate::common::i18n::text(
            "domain.doctors.report.system.information",
        ));

        let info = &report.system_info;

        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.system_status",
            &[
                ("value0", &info.distribution.to_string()),
                ("value1", &info.version.to_string()),
                ("value2", &info.architecture.to_string()),
            ],
        ));

        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.kernel",
            &[("value0", &info.kernel.to_string())],
        ));

        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.hostname",
            &[("value0", &info.hostname.to_string())],
        ));

        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.uptime",
            &[("value0", &info.uptime.to_string())],
        ));

        self.output.info(&crate::common::i18n::plural(
            "domain.doctors.report.cpu.cores",
            info.cpu_count as f64,
            &[(
                "count",
                &self.output.format_count(info.cpu_count as u64).to_string(),
            )],
        ));

        let mem_used = info.memory_total.saturating_sub(info.memory_available);
        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.memory",
            &[
                ("value0", &self.output.format_size(mem_used).to_string()),
                (
                    "value1",
                    &self.output.format_size(info.memory_total).to_string(),
                ),
            ],
        ));

        let disk_used = info.disk_total.saturating_sub(info.disk_available);
        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.disk",
            &[
                ("value0", &self.output.format_size(disk_used).to_string()),
                (
                    "value1",
                    &self.output.format_size(info.disk_total).to_string(),
                ),
            ],
        ));

        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.pkmgr.v",
            &[("value0", &info.pkmgr_version.to_string())],
        ));
    }

    /// Display findings grouped by category
    fn display_findings(&self, report: &HealthReport) {
        // Group findings by category
        let mut by_category: std::collections::HashMap<String, Vec<&Finding>> =
            std::collections::HashMap::new();

        for finding in &report.findings {
            by_category
                .entry(finding.category.clone())
                .or_default()
                .push(finding);
        }

        // Sort categories
        let mut categories: Vec<_> = by_category.keys().cloned().collect();
        categories.sort();

        for category in categories {
            let findings = &by_category[&category];

            // Skip if all findings are OK
            if findings.iter().all(|f| f.severity == Severity::Ok) && !self.output.verbose {
                continue;
            }

            // Get category emoji
            let emoji = match category.as_str() {
                "System" => CheckCategory::System.emoji(),
                "Packages" => CheckCategory::Packages.emoji(),
                "Languages" => CheckCategory::Languages.emoji(),
                "Network" => CheckCategory::Network.emoji(),
                "Storage" => CheckCategory::Storage.emoji(),
                "Security" => CheckCategory::Security.emoji(),
                "Configuration" => CheckCategory::Configuration.emoji(),
                "Cache" => CheckCategory::Cache.emoji(),
                "Repository" => CheckCategory::Repository.emoji(),
                "USB" => CheckCategory::USB.emoji(),
                "Binary" => CheckCategory::Binary.emoji(),
                "Shell" => CheckCategory::Shell.emoji(),
                _ => "📋",
            };

            self.output.section(&crate::common::i18n::text_with(
                "domain.doctors.report.category_heading",
                &[("emoji", emoji), ("category", &category)],
            ));

            for finding in findings {
                self.display_finding(finding);
            }
        }
    }

    /// Display a single finding
    fn display_finding(&self, finding: &Finding) {
        let emoji = finding.severity.emoji();
        let message = format!("{} {}", emoji, finding.message);

        match finding.severity {
            Severity::Ok => {
                if self.output.verbose {
                    self.output.success(&message);
                }
            }
            Severity::Info => self.output.info(&message),
            Severity::Warning => self.output.warn(&message),
            Severity::Error => self.output.error(&message),
            Severity::Critical => self.output.error(&message),
        }

        if let Some(details) = &finding.details {
            self.output.info(&crate::common::i18n::text_with(
                "domain.doctors.report.finding_details",
                &[("details", details)],
            ));
        }

        if let Some(fix) = &finding.fix_hint {
            let fix_emoji = if finding.auto_fixable { "🔧" } else { "💡" };
            self.output.info(&crate::common::i18n::text_with(
                "domain.doctors.report.finding_fix",
                &[("emoji", fix_emoji), ("fix", fix)],
            ));
        }
    }

    /// Display recommendations
    fn display_recommendations(&self, report: &HealthReport) {
        if report.recommendations.is_empty() {
            return;
        }

        self.output.section(&crate::common::i18n::text(
            "domain.doctors.report.recommendations",
        ));

        for recommendation in &report.recommendations {
            self.output.info(&crate::common::i18n::text_with(
                "domain.doctors.report.recommendation",
                &[("recommendation", recommendation)],
            ));
        }
    }

    /// Display footer
    fn display_footer(&self, report: &HealthReport) {
        self.output.section(&crate::common::i18n::text(
            "domain.doctors.report.next.steps",
        ));

        if report.stats.fixable_count > 0 {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.report.run.pkmgr.doctor.fix.to.apply.automa",
            ));
        }

        if report.stats.has_issues() {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.report.review.findings.above.and.apply.sugg",
            ));
        } else {
            self.output.success(&crate::common::i18n::text(
                "domain.doctors.report.your.system.is.healthy",
            ));
        }

        self.output.info(&crate::common::i18n::text_with(
            "domain.doctors.report.check.completed.at",
            &[(
                "value0",
                &crate::format::datetime(&report.timestamp).to_string(),
            )],
        ));
    }

    /// Export report to file
    pub fn export(
        &self,
        report: &HealthReport,
        format: ExportFormat,
        path: Option<PathBuf>,
    ) -> Result<()> {
        let content = match format {
            ExportFormat::Text => self.export_text(report),
            ExportFormat::Markdown => self.export_markdown(report),
            ExportFormat::Json => self.export_json(report)?,
            ExportFormat::Html => self.export_html(report),
        };

        let filename = path.unwrap_or_else(|| {
            let timestamp = report.timestamp.strftime("%Y%m%d_%H%M%S").to_string();
            let extension = match format {
                ExportFormat::Text => "txt",
                ExportFormat::Markdown => "md",
                ExportFormat::Json => "json",
                ExportFormat::Html => "html",
            };
            PathBuf::from(format!("pkmgr_health_report_{}.{}", timestamp, extension))
        });

        fs::write(&filename, content)?;
        self.output.success(&crate::common::i18n::text_with(
            "domain.doctors.report.report.saved.to",
            &[("value0", &format!("{}", filename.display()))],
        ));

        Ok(())
    }

    /// Export as plain text
    fn export_text(&self, report: &HealthReport) -> String {
        let mut content = String::new();

        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.title",
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.export.generated",
            &[("value", &crate::format::datetime(&report.timestamp))],
        ));
        content.push_str("\n\n");

        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.system.information",
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.system_status",
            &[
                ("value0", &report.system_info.distribution),
                ("value1", &report.system_info.version),
                ("value2", &report.system_info.architecture),
            ],
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.kernel",
            &[("value0", &report.system_info.kernel)],
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.hostname",
            &[("value0", &report.system_info.hostname)],
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.uptime",
            &[("value0", &report.system_info.uptime)],
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::plural(
            "domain.doctors.report.cpu.cores",
            report.system_info.cpu_count as f64,
            &[(
                "count",
                &crate::format::count(report.system_info.cpu_count as u64),
            )],
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.memory",
            &[
                (
                    "value0",
                    &crate::format::size(
                        report
                            .system_info
                            .memory_total
                            .saturating_sub(report.system_info.memory_available),
                    ),
                ),
                (
                    "value1",
                    &crate::format::size(report.system_info.memory_total),
                ),
            ],
        ));
        content.push('\n');
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.disk",
            &[
                (
                    "value0",
                    &crate::format::size(
                        report
                            .system_info
                            .disk_total
                            .saturating_sub(report.system_info.disk_available),
                    ),
                ),
                (
                    "value1",
                    &crate::format::size(report.system_info.disk_total),
                ),
            ],
        ));
        content.push_str("\n\n");

        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.health.check.summary",
        ));
        content.push('\n');
        for (key, count) in [
            ("total.checks", report.stats.total()),
            ("passed", report.stats.ok_count),
            ("informational", report.stats.info_count),
            ("warnings", report.stats.warning_count),
            ("errors", report.stats.error_count),
            ("critical", report.stats.critical_count),
            ("auto.fixable", report.stats.fixable_count),
        ] {
            let message = if key == "total.checks" {
                crate::common::i18n::plural("domain.doctors.report.total.checks", count as f64, &[])
            } else if key == "auto.fixable" {
                crate::common::i18n::plural("domain.doctors.report.auto.fixable", count as f64, &[])
            } else {
                let emoji = match key {
                    "passed" => Severity::Ok.emoji(),
                    "informational" => Severity::Info.emoji(),
                    "warnings" => Severity::Warning.emoji(),
                    "errors" => Severity::Error.emoji(),
                    "critical" => Severity::Critical.emoji(),
                    _ => "",
                };
                crate::common::i18n::plural(
                    &format!("domain.doctors.report.{key}"),
                    count as f64,
                    &[("emoji", emoji)],
                )
            };
            content.push_str(&message);
            content.push('\n');
        }
        content.push('\n');

        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.findings",
        ));
        content.push('\n');
        for finding in &report.findings {
            content.push_str(&format!(
                "  [{}] {}: {}\n",
                localized_severity(&finding.severity),
                finding.name,
                finding.message
            ));

            if let Some(details) = &finding.details {
                content.push_str(&crate::common::i18n::text_with(
                    "domain.doctors.report.export.details",
                    &[("value", details)],
                ));
                content.push('\n');
            }

            if let Some(fix) = &finding.fix_hint {
                content.push_str(&crate::common::i18n::text_with(
                    "domain.doctors.report.export.fix",
                    &[("value", fix)],
                ));
                content.push('\n');
            }
        }

        if !report.recommendations.is_empty() {
            content.push('\n');
            content.push_str(&crate::common::i18n::text(
                "domain.doctors.report.recommendations",
            ));
            content.push('\n');
            for rec in &report.recommendations {
                content.push_str(&crate::common::i18n::text_with(
                    "domain.doctors.report.recommendation",
                    &[("recommendation", rec)],
                ));
                content.push('\n');
            }
        }

        content
    }

    /// Export as Markdown
    fn export_markdown(&self, report: &HealthReport) -> String {
        let mut content = String::new();

        content.push_str("# ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.title",
        ));
        content.push_str("\n\n**");
        content.push_str(&crate::common::i18n::text_with(
            "domain.doctors.report.export.generated",
            &[("value", &crate::format::datetime(&report.timestamp))],
        ));
        content.push_str("**\n\n## ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.system.information",
        ));
        content.push_str("\n\n| ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.property",
        ));
        content.push_str(" | ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.value",
        ));
        content.push_str(" |\n");
        content.push_str("|----------|-------|\n");
        for (label, value) in [
            (
                "os",
                format!(
                    "{} {} ({})",
                    report.system_info.distribution,
                    report.system_info.version,
                    report.system_info.architecture
                ),
            ),
            ("kernel", report.system_info.kernel.clone()),
            ("hostname", report.system_info.hostname.clone()),
            ("uptime", report.system_info.uptime.clone()),
            (
                "cpu",
                format!(
                    "{} {}",
                    crate::format::count(report.system_info.cpu_count as u64),
                    crate::common::i18n::text("domain.doctors.report.export.cores")
                ),
            ),
            (
                "memory",
                format!(
                    "{} / {}",
                    crate::format::size(
                        report
                            .system_info
                            .memory_total
                            .saturating_sub(report.system_info.memory_available)
                    ),
                    crate::format::size(report.system_info.memory_total)
                ),
            ),
            (
                "disk",
                format!(
                    "{} / {}",
                    crate::format::size(
                        report
                            .system_info
                            .disk_total
                            .saturating_sub(report.system_info.disk_available)
                    ),
                    crate::format::size(report.system_info.disk_total)
                ),
            ),
        ] {
            content.push_str("| ");
            content.push_str(&crate::common::i18n::text(&format!(
                "domain.doctors.report.export.{label}"
            )));
            content.push_str(" | ");
            content.push_str(&value);
            content.push_str(" |\n");
        }
        content.push_str("\n## ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.health.check.summary",
        ));
        content.push_str("\n\n| ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.status",
        ));
        content.push_str(" | ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.count",
        ));
        content.push_str(" |\n");
        content.push_str("|--------|-------|\n");
        for (key, count) in [
            ("passed", report.stats.ok_count),
            ("info", report.stats.info_count),
            ("warning", report.stats.warning_count),
            ("error", report.stats.error_count),
            ("critical", report.stats.critical_count),
            ("auto_fixable", report.stats.fixable_count),
        ] {
            content.push_str("| ");
            content.push_str(&crate::common::i18n::text(&format!(
                "domain.doctors.report.export.{key}"
            )));
            content.push_str(" | ");
            content.push_str(&crate::format::count(count as u64));
            content.push_str(" |\n");
        }

        content.push_str("\n## ");
        content.push_str(&crate::common::i18n::text(
            "domain.doctors.report.export.findings",
        ));
        content.push_str("\n\n");

        // Group by category
        let mut by_category: std::collections::HashMap<String, Vec<&Finding>> =
            std::collections::HashMap::new();
        for finding in &report.findings {
            by_category
                .entry(finding.category.clone())
                .or_default()
                .push(finding);
        }

        for (category, findings) in by_category {
            content.push_str(&format!("### {}\n\n", category));

            for finding in findings {
                let emoji = finding.severity.emoji();
                content.push_str(&format!(
                    "- {} **{}**: {}\n",
                    emoji, finding.name, finding.message
                ));

                if let Some(details) = &finding.details {
                    content.push_str("  - ");
                    content.push_str(&crate::common::i18n::text_with(
                        "domain.doctors.report.export.details",
                        &[("value", details)],
                    ));
                    content.push('\n');
                }

                if let Some(fix) = &finding.fix_hint {
                    content.push_str("  - ");
                    content.push_str(&crate::common::i18n::text_with(
                        "domain.doctors.report.export.fix",
                        &[("value", fix)],
                    ));
                    content.push('\n');
                }
            }
            content.push('\n');
        }

        if !report.recommendations.is_empty() {
            content.push_str("## ");
            content.push_str(&crate::common::i18n::text(
                "domain.doctors.report.recommendations",
            ));
            content.push_str("\n\n");
            for rec in &report.recommendations {
                content.push_str("- ");
                content.push_str(&crate::common::i18n::text_with(
                    "domain.doctors.report.recommendation",
                    &[("recommendation", rec)],
                ));
                content.push('\n');
            }
        }

        content
    }

    /// Export as JSON
    fn export_json(&self, report: &HealthReport) -> Result<String> {
        serde_json::to_string_pretty(report).context(crate::common::i18n::text(
            "domain.doctors.report.failed.to.serialize.report.to.json",
        ))
    }

    /// Export as HTML
    fn export_html(&self, report: &HealthReport) -> String {
        let markdown = self.export_markdown(report);

        // Basic HTML wrapper with inline CSS
        format!(
            r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="utf-8">
    <title>{}</title>
    <style>
        body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; line-height: 1.6; margin: 40px auto; max-width: 900px; padding: 0 20px; }}
        h1 {{ color: #333; border-bottom: 3px solid #4CAF50; padding-bottom: 10px; }}
        h2 {{ color: #555; margin-top: 30px; }}
        h3 {{ color: #666; }}
        table {{ border-collapse: collapse; width: 100%; margin: 20px 0; }}
        th, td {{ text-align: left; padding: 12px; border: 1px solid #ddd; }}
        th {{ background-color: #4CAF50; color: white; }}
        tr:nth-child(even) {{ background-color: #f2f2f2; }}
        ul {{ margin: 20px 0; }}
        li {{ margin: 10px 0; }}
        code {{ background: #f4f4f4; padding: 2px 6px; border-radius: 3px; }}
    </style>
</head>
<body>
{}
</body>
</html>"#,
            crate::common::i18n::text("domain.doctors.report.export.title"),
            markdown_to_html(&markdown)
        )
    }
}

/// Export format options
pub enum ExportFormat {
    Text,
    Markdown,
    Json,
    Html,
}

/// Basic markdown to HTML conversion
fn markdown_to_html(markdown: &str) -> String {
    let mut html = String::new();
    let mut in_list = false;
    let mut in_table = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if in_list {
                html.push_str("</ul>\n");
                in_list = false;
            }
            if in_table {
                html.push_str("</tbody></table>\n");
                in_table = false;
            }
            continue;
        }
        let heading_level = trimmed
            .chars()
            .take_while(|character| *character == '#')
            .count();
        if (1..=6).contains(&heading_level) && trimmed[heading_level..].starts_with(' ') {
            close_markdown_blocks(&mut html, &mut in_list, &mut in_table);
            let text = markdown_inline(&trimmed[heading_level + 1..]);
            html.push_str(&format!("<h{heading_level}>{text}</h{heading_level}>\n"));
        } else if let Some(item) = trimmed.strip_prefix("- ") {
            if in_table {
                html.push_str("</tbody></table>\n");
                in_table = false;
            }
            if !in_list {
                html.push_str("<ul>\n");
                in_list = true;
            }
            html.push_str(&format!("<li>{}</li>\n", markdown_inline(item)));
        } else if trimmed.starts_with('|') {
            if in_list {
                html.push_str("</ul>\n");
                in_list = false;
            }
            let cells: Vec<_> = trimmed
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect();
            if cells
                .iter()
                .all(|cell| cell.chars().all(|c| c == '-' || c == ':'))
            {
                continue;
            }
            let is_header = !in_table;
            if !in_table {
                html.push_str("<table><tbody>\n");
                in_table = true;
            }
            html.push_str("<tr>");
            for cell in cells {
                let tag = if is_header { "th" } else { "td" };
                html.push_str(&format!("<{tag}>{}</{tag}>", markdown_inline(cell)));
            }
            html.push_str("</tr>\n");
        } else {
            close_markdown_blocks(&mut html, &mut in_list, &mut in_table);
            html.push_str(&format!("<p>{}</p>\n", markdown_inline(trimmed)));
        }
    }
    close_markdown_blocks(&mut html, &mut in_list, &mut in_table);
    html
}

fn close_markdown_blocks(html: &mut String, in_list: &mut bool, in_table: &mut bool) {
    if *in_list {
        html.push_str("</ul>\n");
        *in_list = false;
    }
    if *in_table {
        html.push_str("</tbody></table>\n");
        *in_table = false;
    }
}

fn markdown_inline(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    let bold = replace_markdown_pair(&escaped, "**", "<strong>", "</strong>");
    replace_markdown_pair(&bold, "*", "<em>", "</em>")
}

fn replace_markdown_pair(input: &str, marker: &str, opening: &str, closing: &str) -> String {
    let mut pieces = input.split(marker);
    let mut result = pieces.next().unwrap_or_default().to_string();
    for (index, piece) in pieces.enumerate() {
        result.push_str(if index % 2 == 0 { opening } else { closing });
        result.push_str(piece);
    }
    result
}

fn localized_severity(severity: &Severity) -> String {
    let key = match severity {
        Severity::Ok => "passed",
        Severity::Info => "info",
        Severity::Warning => "warning",
        Severity::Error => "error",
        Severity::Critical => "critical",
    };
    crate::common::i18n::text(&format!("domain.doctors.report.export.{key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::{Finding, Severity, SystemInfo};

    fn report() -> HealthReport {
        let system_info = SystemInfo {
            os: "Linux".to_string(),
            distribution: "Example Linux".to_string(),
            version: "1".to_string(),
            kernel: "6.1".to_string(),
            architecture: "x86_64".to_string(),
            hostname: "test-host".to_string(),
            uptime: "2 hours".to_string(),
            cpu_count: 4,
            memory_total: 8 * 1024 * 1024 * 1024,
            memory_available: 4 * 1024 * 1024 * 1024,
            disk_total: 100 * 1024 * 1024 * 1024,
            disk_available: 50 * 1024 * 1024 * 1024,
            pkmgr_version: "1.0.0".to_string(),
        };
        let mut report = HealthReport::new(system_info);
        report.add_finding(
            Finding::new("Storage", "Disk Space", Severity::Warning, "Low space")
                .with_details("50 GB remains")
                .with_fix("Clean unused files", true),
        );
        report
            .recommendations
            .push("Review storage usage".to_string());
        report.generate_recommendations();
        report
    }

    fn formatter() -> ReportFormatter {
        ReportFormatter::new(Output::new("never".to_string(), false))
    }

    #[test]
    fn report_text_contains_system_counts_findings_and_recommendations() {
        let text = formatter().export_text(&report());
        assert!(text.contains(&crate::common::i18n::text(
            "domain.doctors.report.export.title"
        )));
        assert!(text.contains("Example Linux"));
        assert!(text.contains(&crate::common::i18n::plural(
            "domain.doctors.report.total.checks",
            1.0,
            &[],
        )));
        assert!(text.contains("Disk Space"));
        assert!(text.contains("Clean unused files"));
        assert!(text.contains("Consider cleaning cache"));
    }

    #[test]
    fn markdown_contains_finding_details_fixes_and_recommendations() {
        let markdown = formatter().export_markdown(&report());
        assert!(markdown.contains(&format!(
            "# {}",
            crate::common::i18n::text("domain.doctors.report.export.title")
        )));
        assert!(markdown.contains("### Storage"));
        assert!(markdown.contains("50 GB remains"));
        assert!(markdown.contains("Clean unused files"));
        assert!(markdown.contains("Consider cleaning cache"));
    }

    #[test]
    fn json_export_serializes_the_complete_report() {
        let json = formatter()
            .export_json(&report())
            .expect("serialize report");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(value["system_info"]["hostname"], "test-host");
        assert_eq!(value["findings"][0]["name"], "Disk Space");
        assert_eq!(value["stats"]["warning_count"], 1);
    }

    #[test]
    fn html_export_escapes_untrusted_finding_text() {
        let mut report = report();
        report.findings[0].message = "<script>alert(1)</script> & unsafe".to_string();
        let html = formatter().export_html(&report);
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; unsafe"));
        assert!(html.contains("<h1>"));
    }

    #[test]
    fn report_export_writes_requested_format_to_the_requested_path() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("health.md");
        formatter()
            .export(&report(), ExportFormat::Markdown, Some(path.clone()))
            .expect("write report");
        let saved = fs::read_to_string(path).expect("read report file");
        assert!(saved.contains(&format!(
            "# {}",
            crate::common::i18n::text("domain.doctors.report.export.title")
        )));
    }

    #[test]
    fn markdown_html_conversion_handles_headings_lists_and_inline_markers() {
        let html = markdown_to_html("# Title\n\n## Section\n\n- item **bold** *emphasis*");
        assert!(html.contains("<h1>Title"));
        assert!(html.contains("<h2>Section"));
        assert!(html.contains("<li>item <strong>bold</strong> <em>emphasis</em>"));
    }

    #[test]
    fn display_covers_severity_category_details_and_recommendation_branches() {
        let mut report = report();
        for (category, severity) in [
            ("System", Severity::Ok),
            ("Packages", Severity::Info),
            ("Languages", Severity::Warning),
            ("Network", Severity::Error),
            ("Storage", Severity::Critical),
            ("Security", Severity::Ok),
            ("Configuration", Severity::Info),
            ("Cache", Severity::Warning),
            ("Repository", Severity::Error),
            ("USB", Severity::Critical),
            ("Binary", Severity::Info),
            ("Shell", Severity::Warning),
            ("Other", Severity::Error),
        ] {
            report.add_finding(
                Finding::new(category, "Check", severity, "finding message")
                    .with_details("finding details")
                    .with_fix("suggested fix", true),
            );
        }
        report.generate_recommendations();

        formatter().display(&report);
        ReportFormatter::new(Output::new("never".to_string(), true)).display(&report);
    }
}
