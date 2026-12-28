use crate::commands::Cli;
use crate::core::config::Config;
use crate::ui::output::Output;
use anyhow::Result;
use clap::Subcommand;

#[derive(Debug, Subcommand, Clone)]
pub enum UsbCommands {
    /// Launch interactive USB wizard
    Interactive,
    /// List USB devices
    List,
    /// Completely wipe USB device
    Erase {
        device: String,
        #[arg(long, default_value = "auto")]
        filesystem: String,
    },
    /// Write single ISO to USB (dd-style)
    Write { iso_file: String, device: String },
}

pub async fn execute(cmd: UsbCommands, cli: &Cli, _config: &Config, output: &Output) -> Result<()> {
    match cmd {
        UsbCommands::Interactive => {
            let wizard = crate::usb::wizard::UsbWizard::new(output.clone());
            wizard.run().await?;
        }
        UsbCommands::List => {
            list_usb_devices(output)?;
        }
        UsbCommands::Erase { device, filesystem } => {
            erase_device(&device, &filesystem, cli.yes, output).await?;
        }
        UsbCommands::Write { iso_file, device } => {
            write_iso(&iso_file, &device, cli.yes, output).await?;
        }
    }
    Ok(())
}

fn list_usb_devices(output: &Output) -> Result<()> {
    use crate::usb::device::DeviceDetector;

    output.section(&crate::common::i18n::text("commands.usb.devices_title"));
    output.progress(&crate::common::i18n::text("commands.usb.detecting"));

    let detector = DeviceDetector::new();
    let devices = detector.list_usb_devices()?;

    if devices.is_empty() {
        output.warn(&crate::common::i18n::text("commands.usb.none_detected"));
        return Ok(());
    }

    for device in devices {
        let status = if device.is_mounted {
            crate::common::i18n::text("commands.usb.mounted")
        } else {
            crate::common::i18n::text("commands.usb.unmounted")
        };
        let fs = device.filesystem.as_deref().unwrap_or("unknown");

        output.info(&crate::common::i18n::text_with(
            "commands.usb.device_line",
            &[
                ("path", &device.path.display().to_string()),
                ("name", &device.name),
                ("size", &output.format_size(device.size_bytes)),
                ("filesystem", fs),
                ("status", &status),
            ],
        ));
    }

    Ok(())
}

async fn erase_device(
    device_path: &str,
    filesystem: &str,
    yes: bool,
    output: &Output,
) -> Result<()> {
    use crate::usb::device::DeviceDetector;
    use crate::usb::writer::UsbWriter;
    use std::path::PathBuf;

    output.print_header(&crate::common::i18n::text_with(
        "commands.usb.erase_header",
        &[("path", device_path)],
    ));

    let detector = DeviceDetector::new();
    let devices = detector.list_usb_devices()?;

    let device_pathbuf = PathBuf::from(device_path);
    let device = devices
        .iter()
        .find(|d| d.path == device_pathbuf)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "{}",
                crate::common::i18n::text_with(
                    "commands.usb.device_not_found",
                    &[("path", device_path)]
                )
            )
        })?;

    // Confirm with user
    let prompt = output.prompt();

    output.warn(&crate::common::i18n::text_with(
        "commands.usb.erase_warning",
        &[
            ("path", &device.path.display().to_string()),
            ("name", &device.name),
            ("size", &output.format_size(device.size_bytes)),
        ],
    ));

    if !yes
        && !prompt.destructive_confirm(
            &crate::common::i18n::text("commands.usb.erase_confirm"),
            "YES",
        )?
    {
        output.info(&crate::common::i18n::text("commands.usb.cancelled"));
        return Ok(());
    }

    let writer = UsbWriter::new(output.clone());
    writer.erase_device(device, filesystem).await?;

    Ok(())
}

async fn write_iso(iso_file: &str, device_path: &str, yes: bool, output: &Output) -> Result<()> {
    use crate::usb::device::DeviceDetector;
    use crate::usb::writer::UsbWriter;
    use std::path::{Path, PathBuf};

    output.print_header(&crate::common::i18n::text("commands.usb.write_header"));

    // Check ISO exists
    let iso_path = Path::new(iso_file);
    if !iso_path.exists() {
        anyhow::bail!(
            "{}",
            crate::common::i18n::text_with("commands.usb.iso_not_found", &[("path", iso_file)])
        );
    }

    let (checksum_path, signature_path) = crate::iso::manager::sidecar_paths(iso_path);
    let verifier = crate::iso::verification::IsoVerifier::new(output.clone());
    let verified = verifier
        .verify(
            iso_path,
            checksum_path.as_deref(),
            signature_path.as_deref(),
        )
        .await?;
    if !verified && (checksum_path.is_some() || signature_path.is_some()) {
        anyhow::bail!(
            "{}",
            crate::common::i18n::text("commands.usb.iso_verification_failed")
        );
    }

    // Find device
    let detector = DeviceDetector::new();
    let devices = detector.list_usb_devices()?;

    let device_pathbuf = PathBuf::from(device_path);
    let device = devices
        .iter()
        .find(|d| d.path == device_pathbuf)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "{}",
                crate::common::i18n::text_with(
                    "commands.usb.device_not_found",
                    &[("path", device_path)]
                )
            )
        })?;

    // Confirm with user
    let prompt = output.prompt();

    output.warn(&crate::common::i18n::text_with(
        "commands.usb.overwrite_warning",
        &[
            ("path", &device.path.display().to_string()),
            ("name", &device.name),
            ("size", &output.format_size(device.size_bytes)),
        ],
    ));

    if !yes && !prompt.confirm(&crate::common::i18n::text("commands.usb.continue_confirm"))? {
        output.info(&crate::common::i18n::text("commands.usb.cancelled"));
        return Ok(());
    }

    let writer = UsbWriter::new(output.clone());
    writer.write_iso(iso_path, device, true).await?;

    Ok(())
}
