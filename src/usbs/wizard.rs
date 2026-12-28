use super::device::DeviceDetector;
use super::writer::UsbWriter;
use super::{UsbDevice, UsbOperation};
use crate::ui::output::Output;
use crate::ui::prompt::Prompt;
use anyhow::Result;
use std::path::PathBuf;

pub struct UsbWizard {
    output: Output,
    prompt: Prompt,
    detector: DeviceDetector,
}

enum OperationSelection {
    Run(UsbOperation),
    Back,
    Quit,
}

impl UsbWizard {
    pub fn new(output: Output) -> Self {
        let prompt = output.prompt();
        Self {
            output,
            prompt,
            detector: DeviceDetector::new(),
        }
    }

    /// Launch the interactive USB wizard
    pub async fn run(&self) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.usbs.wizard.usb.device.setup.wizard",
        ));

        loop {
            // Step 1: Device Selection
            let device = match self.select_device().await? {
                Some(device) => device,
                None => {
                    self.output.info(&crate::common::i18n::text(
                        "domain.usbs.wizard.no.usb.devices.selected.exiting.wiza",
                    ));
                    return Ok(());
                }
            };

            // Step 2: Operation Selection
            let operation = match self.select_operation(&device).await? {
                OperationSelection::Run(operation) => operation,
                OperationSelection::Back => continue,
                OperationSelection::Quit => return Ok(()),
            };

            // Step 3: Execute Operation
            match self.execute_operation(operation, &device).await {
                Ok(_) => {
                    self.output.success(&crate::common::i18n::text(
                        "domain.usbs.wizard.operation.completed.successfully",
                    ));

                    if !self.prompt.confirm(&crate::common::i18n::text(
                        "domain.usbs.wizard.do.you.want.to.perform.another.usb.o",
                    ))? {
                        break;
                    }
                }
                Err(e) => {
                    self.output.error(&crate::common::i18n::text_with(
                        "domain.usbs.wizard.operation.failed",
                        &[("value0", &format!("{}", e))],
                    ));

                    if !self.prompt.confirm(&crate::common::i18n::text(
                        "domain.usbs.wizard.do.you.want.to.try.again",
                    ))? {
                        break;
                    }
                }
            }
        }

        Ok(())
    }

    /// Select a USB device
    async fn select_device(&self) -> Result<Option<UsbDevice>> {
        self.output.progress(&crate::common::i18n::text(
            "domain.usbs.wizard.detecting.usb.devices",
        ));

        let devices = self.detector.list_usb_devices()?;

        if devices.is_empty() {
            self.output.warn(&crate::common::i18n::text(
                "domain.usbs.wizard.no.usb.devices.detected",
            ));
            self.output.info(&crate::common::i18n::text(
                "domain.usbs.wizard.please.insert.a.usb.device.and.try.a",
            ));
            return Ok(None);
        }

        // Display device list
        self.output.section(&crate::common::i18n::text(
            "domain.usbs.wizard.detected.usb.devices",
        ));

        for (i, device) in devices.iter().enumerate() {
            let _status = if device.is_mounted {
                "mounted"
            } else {
                "unmounted"
            };

            let unknown = "unknown".to_string();
            let filesystem = device.filesystem.as_ref().unwrap_or(&unknown);

            let size = format!("{}, {filesystem}", device.format_size());
            println!(
                "{}. {}",
                i + 1,
                crate::common::i18n::text_with(
                    "ui.usb.device_choice",
                    &[
                        ("device", &device.path.display().to_string()),
                        ("name", &device.name),
                        ("size", &size),
                    ],
                )
            );

            if device.is_mounted {
                for mount_point in &device.mount_points {
                    println!(
                        "   {}",
                        crate::common::i18n::text_with(
                            "messages.usb_mounted_at",
                            &[("path", &mount_point.display().to_string())],
                        )
                    );
                }
            }
        }

        println!();
        println!("{}", crate::common::i18n::text("ui.usb.refresh"));
        println!("{}", crate::common::i18n::text("ui.usb.quit"));
        println!();

        loop {
            let choice = self.prompt.input(&crate::common::i18n::text_with(
                "ui.usb.select_device",
                &[("last", &devices.len().to_string())],
            ))?;

            match choice.to_lowercase().as_str() {
                "r" => return Box::pin(self.select_device()).await,
                "q" => return Ok(None),
                _ => {
                    if let Some(index) = selected_index(&choice, devices.len()) {
                        return Ok(Some(devices[index].clone()));
                    }
                    self.output.warn(&crate::common::i18n::text(
                        "domain.usbs.wizard.invalid.selection.please.try.again",
                    ));
                }
            }
        }
    }

    /// Select operation to perform
    async fn select_operation(&self, device: &UsbDevice) -> Result<OperationSelection> {
        self.output.section(&crate::common::i18n::text(
            "domain.usbs.wizard.select_operation_heading",
        ));

        println!(
            "{}",
            crate::common::i18n::text_with(
                "domain.doctors.checker.name.usb_device",
                &[(
                    "device",
                    &format!("{} ({})", device.name, device.format_size())
                )],
            )
        );
        println!();
        println!(
            "1. {}",
            crate::common::i18n::text("cli.commands.usb.commands.write.about")
        );
        println!(
            "2. {}",
            crate::common::i18n::text("cli.commands.usb.commands.erase.about")
        );
        println!(
            "B. {}",
            crate::common::i18n::text("messages.back_to_device_selection")
        );
        println!("{}", crate::common::i18n::text("ui.usb.quit"));
        println!();

        loop {
            let choice = self.prompt.input(&crate::common::i18n::text(
                "domain.usbs.wizard.select.operation.1.2",
            ))?;

            match choice.to_lowercase().as_str() {
                "1" => {
                    // Write single ISO
                    if let Some(iso_path) = self.select_iso().await? {
                        return Ok(OperationSelection::Run(UsbOperation::WriteSingle {
                            iso_path,
                            device: device.path.clone(),
                        }));
                    }
                }
                "2" => {
                    // Erase device
                    self.output.error(&crate::common::i18n::text_with(
                        "domain.usbs.wizard.warning.this.will.permanently.erase.all.data.on",
                        &[("value0", &format!("{}", device.path.display()))],
                    ));

                    let confirm = self.prompt.input(&crate::common::i18n::text(
                        "domain.usbs.wizard.type.yes.in.capitals.to.confirm",
                    ))?;
                    if confirm == "YES" {
                        return Ok(OperationSelection::Run(UsbOperation::Erase {
                            device: device.path.clone(),
                        }));
                    } else {
                        self.output.info(&crate::common::i18n::text(
                            "domain.usbs.wizard.erase.cancelled",
                        ));
                    }
                }
                "b" => return Ok(OperationSelection::Back),
                "q" => return Ok(OperationSelection::Quit),
                _ => {
                    self.output.warn(&crate::common::i18n::text(
                        "domain.usbs.wizard.invalid.selection.please.try.again",
                    ));
                }
            }
        }
    }

    /// Select an ISO file
    async fn select_iso(&self) -> Result<Option<PathBuf>> {
        // First check for downloaded ISOs
        let iso_dir = dirs::home_dir()
            .map(|h| h.join("Downloads/ISOs"))
            .unwrap_or_else(|| PathBuf::from("/tmp"));

        if iso_dir.exists() {
            self.output.info(&crate::common::i18n::text_with(
                "domain.usbs.wizard.looking.for.isos.in",
                &[("value0", &format!("{}", iso_dir.display()))],
            ));

            let mut isos = Vec::new();

            // Recursively find all ISO files
            for entry in walkdir::WalkDir::new(&iso_dir)
                .follow_links(true)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if entry
                    .path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("iso"))
                {
                    isos.push(entry.path().to_path_buf());
                }
            }

            if !isos.is_empty() {
                self.output.section(&crate::common::i18n::text(
                    "domain.usbs.wizard.available.iso.files",
                ));

                for (i, iso) in isos.iter().enumerate() {
                    let name = iso
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("unknown");

                    let size = tokio::fs::metadata(iso)
                        .await
                        .map(|m| format_size(m.len()))
                        .unwrap_or_else(|_| "unknown".to_string());

                    println!(
                        "{}. {} {}",
                        i + 1,
                        name,
                        crate::common::i18n::text_with("ui.usb.device_size", &[("size", &size)])
                    );
                }

                println!();
                println!(
                    "M. {}",
                    crate::common::i18n::text("domain.usbs.wizard.enter.iso.file.path.or.cancel")
                );
                println!(
                    "D. {}",
                    crate::common::i18n::text(
                        "domain.usbs.wizard.use.pkmgr.iso.install.distro.to.down"
                    )
                );
                println!("C. {}", crate::common::i18n::text("messages.cancel_action"));
                println!();

                loop {
                    let choice = self.prompt.input(&crate::common::i18n::text_with(
                        "messages.select_iso",
                        &[("last", &isos.len().to_string())],
                    ))?;

                    match choice.to_lowercase().as_str() {
                        "m" => break, // Fall through to manual entry
                        "d" => {
                            self.output.info(&crate::common::i18n::text(
                                "domain.usbs.wizard.use.pkmgr.iso.install.distro.to.down",
                            ));
                            return Ok(None);
                        }
                        "c" => return Ok(None),
                        _ => {
                            if let Some(index) = selected_index(&choice, isos.len()) {
                                return Ok(Some(isos[index].clone()));
                            }
                            self.output.warn(&crate::common::i18n::text(
                                "domain.usbs.wizard.invalid.selection.please.try.again",
                            ));
                        }
                    }
                }
            }
        }

        // Manual path entry
        let path = self.prompt.input(&crate::common::i18n::text(
            "domain.usbs.wizard.enter.iso.file.path.or.cancel",
        ))?;

        if path.to_lowercase() == "cancel" {
            return Ok(None);
        }

        let iso_path = PathBuf::from(path);

        if !iso_path.exists() {
            self.output.error(&crate::common::i18n::text_with(
                "domain.usbs.wizard.file.not.found",
                &[("value0", &format!("{}", iso_path.display()))],
            ));
            return Ok(None);
        }

        if iso_path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| !ext.eq_ignore_ascii_case("iso"))
        {
            self.output.warn(&crate::common::i18n::text(
                "domain.usbs.wizard.file.does.not.appear.to.be.an.iso.fi",
            ));
            if !self.prompt.confirm(&crate::common::i18n::text(
                "domain.usbs.wizard.continue.anyway",
            ))? {
                return Ok(None);
            }
        }

        Ok(Some(iso_path))
    }

    /// Execute the selected operation
    async fn execute_operation(&self, operation: UsbOperation, device: &UsbDevice) -> Result<()> {
        let mut operation_device = device.clone();
        // First unmount the device if needed
        if operation_device.is_mounted {
            self.output.with_spinner_sync(
                &crate::common::i18n::text("domain.usbs.wizard.unmounting.device"),
                || self.detector.unmount_device(&operation_device),
            )?;
            operation_device.is_mounted = false;
        }

        let writer = UsbWriter::new(self.output.clone());

        match operation {
            UsbOperation::WriteSingle {
                iso_path,
                device: device_path,
            } => {
                // Confirm operation
                self.output.warn(&crate::common::i18n::text_with(
                    "domain.usbs.wizard.this.will.overwrite.all.data.on",
                    &[("value0", &format!("{}", device_path.display()))],
                ));

                if !self.prompt.confirm(&crate::common::i18n::text(
                    "domain.usbs.wizard.continue_prompt",
                ))? {
                    return Ok(());
                }

                writer.write_iso(&iso_path, &operation_device, true).await?;

                self.output.with_spinner_sync(
                    &crate::common::i18n::text("domain.usbs.wizard.safely.ejecting.device"),
                    || self.detector.eject_device(&operation_device),
                )?;
            }

            UsbOperation::Erase {
                device: _device_path,
            } => {
                // Determine filesystem
                let filesystem = erase_filesystem(device.size_gb());

                writer.erase_device(&operation_device, filesystem).await?;
            }
        }

        Ok(())
    }
}

fn selected_index(choice: &str, item_count: usize) -> Option<usize> {
    choice
        .parse::<usize>()
        .ok()
        .filter(|index| *index > 0 && *index <= item_count)
        .map(|index| index - 1)
}

fn erase_filesystem(size_gb: f64) -> &'static str {
    if size_gb > 32.0 { "exfat" } else { "fat32" }
}

fn format_size(bytes: u64) -> String {
    crate::format::size(bytes)
}

#[cfg(test)]
mod tests {
    use super::{erase_filesystem, format_size, selected_index};

    #[test]
    fn device_and_iso_selection_requires_an_in_range_one_based_number() {
        assert_eq!(selected_index("1", 3), Some(0));
        assert_eq!(selected_index("3", 3), Some(2));
        for choice in ["", "0", "4", "-1", "q", " 1"] {
            assert_eq!(selected_index(choice, 3), None);
        }
        assert_eq!(selected_index("1", 0), None);
    }

    #[test]
    fn erase_format_uses_fat32_through_32_gb_and_exfat_above_it() {
        assert_eq!(erase_filesystem(4.0), "fat32");
        assert_eq!(erase_filesystem(32.0), "fat32");
        assert_eq!(erase_filesystem(32.01), "exfat");
    }

    #[test]
    fn wizard_size_formatter_covers_bytes_and_binary_units() {
        assert_eq!(format_size(1), "1 byte");
        assert_eq!(format_size(1024), "1 kilobyte");
        assert_eq!(format_size(1024 * 1024), "1 megabyte");
        assert_eq!(format_size(1024 * 1024 * 1024), "1 gigabyte");
        assert_eq!(format_size(1024_u64.pow(4)), "1 terabyte");
    }
}
