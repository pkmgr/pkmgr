use super::UsbDevice;
use crate::core::process::Command;
use crate::ui::output::Output;
use crate::ui::progress::ProgressManager;
use anyhow::{Context, Result, bail};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

pub struct UsbWriter {
    output: Output,
}

impl UsbWriter {
    pub fn new(output: Output) -> Self {
        Self { output }
    }

    /// Write an ISO to a USB device (dd-style)
    pub async fn write_iso(&self, iso_path: &Path, device: &UsbDevice, verify: bool) -> Result<()> {
        // Safety checks
        if !device.is_removable {
            bail!(
                "Device {} is not removable. Refusing to write for safety.",
                device.path.display()
            );
        }

        if !super::is_device_safe(&device.path)? {
            bail!("Device {} is not safe to write to.", device.path.display());
        }

        // Check ISO exists and get size
        let iso_metadata = tokio::fs::metadata(iso_path)
            .await
            .context("Failed to read ISO file")?;
        let iso_size = iso_metadata.len();

        // Check device has enough space
        if iso_size > device.size_bytes {
            bail!(
                "ISO size ({}) exceeds device capacity ({})",
                self.output.format_size(iso_size),
                self.output.format_size(device.size_bytes)
            );
        }

        self.output.info(&format!(
            "Writing {} ({}) to {}",
            iso_path.display(),
            self.output.format_size(iso_size),
            device.path.display()
        ));

        // Progress tracking
        let bytes_written = Arc::new(AtomicU64::new(0));
        let should_stop = Arc::new(AtomicBool::new(false));

        // Start progress display task
        let (progress_tx, mut progress_rx) = mpsc::channel::<ProgressUpdate>(32);

        let progress_handle = {
            let progress_manager = self.output.progress_manager();
            let output = self.output.clone();
            let show_progress_bar = self.output.progress_bar_enabled();
            let iso_name = iso_path.display().to_string();
            let device_name = device.path.display().to_string();
            let progress = show_progress_bar
                .then(|| progress_manager.create_usb_bar(iso_size, &iso_name, &device_name));
            let progress_name = format!("{iso_name} -> {device_name}");
            let total_bytes = iso_size;

            tokio::spawn(async move {
                let started = Instant::now();
                let mut last_progress = started;

                while let Some(update) = progress_rx.recv().await {
                    match update {
                        ProgressUpdate::Progress { bytes } => {
                            if let Some(progress) = &progress {
                                progress_manager.update_download_bar(
                                    progress,
                                    &progress_name,
                                    bytes,
                                    total_bytes,
                                    bytes,
                                    started,
                                );
                            } else if last_progress.elapsed() >= Duration::from_secs(1) {
                                output.progress(&ProgressManager::download_message(
                                    &progress_name,
                                    bytes,
                                    total_bytes,
                                    bytes,
                                    started,
                                ));
                                last_progress = Instant::now();
                            }
                        }
                        ProgressUpdate::Complete => {
                            if let Some(progress) = &progress {
                                progress.finish_and_clear();
                            } else {
                                output.success(&ProgressManager::download_message(
                                    &progress_name,
                                    total_bytes,
                                    total_bytes,
                                    total_bytes,
                                    started,
                                ));
                            }
                            break;
                        }
                        ProgressUpdate::Failed => {
                            if let Some(progress) = &progress {
                                progress_manager.finish_with_error(progress, "USB write failed");
                            }
                            break;
                        }
                    }
                }
            })
        };

        // Perform the actual write in a blocking task
        let iso_path = iso_path.to_path_buf();
        let iso_path_for_verify = iso_path.clone();
        let device_path = device.path.clone();
        let bytes_written_clone = bytes_written.clone();
        let should_stop_clone = should_stop.clone();
        let progress_tx_clone = progress_tx.clone();

        let write_result = tokio::task::spawn_blocking(move || {
            write_iso_blocking(
                &iso_path,
                &device_path,
                bytes_written_clone,
                should_stop_clone,
                progress_tx_clone,
            )
        })
        .await
        .map_err(anyhow::Error::from)
        .and_then(|result| result);

        let progress_update = if write_result.is_ok() {
            ProgressUpdate::Complete
        } else {
            ProgressUpdate::Failed
        };
        let _ = progress_tx.send(progress_update).await;
        progress_handle.await?;

        write_result?;

        // Sync to ensure all data is written
        #[cfg(unix)]
        {
            self.output
                .with_spinner("Syncing data to device", async {
                    let status = Command::new("sync")
                        .status()
                        .await
                        .context("Failed to sync data")?;
                    if !status.success() {
                        bail!("Syncing data to the USB device failed");
                    }
                    Ok::<(), anyhow::Error>(())
                })
                .await?;
        }

        if verify {
            self.output
                .with_spinner(
                    "Verifying written data",
                    self.verify_write(&iso_path_for_verify, &device.path, iso_size),
                )
                .await?;
            self.output.success("Verification complete");
        }

        self.output.success(&format!(
            "Successfully wrote ISO to {}",
            device.path.display()
        ));

        Ok(())
    }

    /// Verify that the ISO was written correctly
    async fn verify_write(&self, iso_path: &Path, device_path: &Path, size: u64) -> Result<()> {
        let iso_path = iso_path.to_path_buf();
        let device_path = device_path.to_path_buf();

        // Calculate checksums in parallel
        let iso_checksum_task =
            tokio::task::spawn_blocking(move || calculate_checksum(&iso_path, size));

        let device_checksum_task =
            tokio::task::spawn_blocking(move || calculate_checksum(&device_path, size));

        let iso_checksum = iso_checksum_task.await??;
        let device_checksum = device_checksum_task.await??;

        if iso_checksum != device_checksum {
            bail!("Verification failed: Checksums do not match");
        }

        Ok(())
    }

    /// Erase a USB device completely
    pub async fn erase_device(&self, device: &UsbDevice, filesystem: &str) -> Result<()> {
        if !device.is_removable {
            bail!(
                "Device {} is not removable. Refusing to erase for safety.",
                device.path.display()
            );
        }

        if !super::is_device_safe(&device.path)? {
            bail!("Device {} is not safe to erase.", device.path.display());
        }

        self.output.warn(&format!(
            "Erasing {} will permanently delete all data!",
            device.path.display()
        ));

        // Zero out the first and last MB to clear partition tables
        let device_path = device.path.clone();
        let size = device.size_bytes;

        self.output
            .with_spinner("Wiping partition tables", async move {
                tokio::task::spawn_blocking(move || wipe_device_headers(&device_path, size)).await?
            })
            .await?;

        // Create new filesystem
        #[cfg(unix)]
        {
            let mkfs_cmd = match filesystem {
                "fat32" | "vfat" => "mkfs.vfat",
                "exfat" => "mkfs.exfat",
                "ext4" => "mkfs.ext4",
                "ntfs" => "mkfs.ntfs",
                _ => bail!("Unsupported filesystem: {}", filesystem),
            };

            self.output
                .with_spinner(
                    &format!("Creating {} filesystem", filesystem.to_uppercase()),
                    async {
                        let output = Command::new(mkfs_cmd)
                            .arg("-F")
                            .arg(&device.path)
                            .output()
                            .await
                            .context("Failed to create filesystem")?;
                        if !output.status.success() {
                            bail!(
                                "Failed to create {} filesystem: {}",
                                filesystem,
                                String::from_utf8_lossy(&output.stderr).trim()
                            );
                        }
                        Ok::<(), anyhow::Error>(())
                    },
                )
                .await?;
        }

        self.output.success(&format!(
            "Successfully erased and formatted {} as {}",
            device.path.display(),
            filesystem.to_uppercase()
        ));

        Ok(())
    }
}

enum ProgressUpdate {
    Progress { bytes: u64 },
    Complete,
    Failed,
}

fn write_iso_blocking(
    iso_path: &Path,
    device_path: &Path,
    bytes_written: Arc<AtomicU64>,
    should_stop: Arc<AtomicBool>,
    progress_tx: mpsc::Sender<ProgressUpdate>,
) -> Result<()> {
    let iso_file = File::open(iso_path).context("Failed to open ISO file")?;
    let mut reader = BufReader::with_capacity(4 * 1024 * 1024, iso_file); // 4MB buffer

    let device_file = OpenOptions::new()
        .write(true)
        .open(device_path)
        .context("Failed to open USB device for writing")?;
    let mut writer = BufWriter::with_capacity(4 * 1024 * 1024, device_file); // 4MB buffer

    let mut buffer = vec![0u8; 1024 * 1024]; // 1MB chunks
    let mut total_written = 0u64;
    let mut last_progress_update = Instant::now();

    loop {
        if should_stop.load(Ordering::Relaxed) || crate::core::shutdown::is_requested() {
            writer
                .flush()
                .context("Failed to flush partial USB write during shutdown")?;
            bail!("Write operation cancelled");
        }

        let bytes_read = reader
            .read(&mut buffer)
            .context("Failed to read from ISO")?;

        if bytes_read == 0 {
            break; // EOF
        }

        writer
            .write_all(&buffer[..bytes_read])
            .context("Failed to write to USB device")?;

        total_written += bytes_read as u64;
        bytes_written.store(total_written, Ordering::Relaxed);

        // Send progress update
        if last_progress_update.elapsed() >= Duration::from_millis(100) {
            let _ = progress_tx.blocking_send(ProgressUpdate::Progress {
                bytes: total_written,
            });
            last_progress_update = Instant::now();
        }
    }

    // Flush remaining data
    writer
        .flush()
        .context("Failed to flush data to USB device")?;

    // Send final progress
    let _ = progress_tx.blocking_send(ProgressUpdate::Progress {
        bytes: total_written,
    });

    Ok(())
}

fn wipe_device_headers(device_path: &Path, device_size: u64) -> Result<()> {
    let mut device = OpenOptions::new()
        .write(true)
        .open(device_path)
        .context("Failed to open device for wiping")?;

    // Zero out first 1MB
    let zeros = vec![0u8; 1024 * 1024];
    device
        .write_all(&zeros)
        .context("Failed to wipe device header")?;

    // Zero out last 1MB
    use std::io::Seek;
    if device_size > 1024 * 1024 {
        device
            .seek(std::io::SeekFrom::End(-(1024 * 1024)))
            .context("Failed to seek to end of device")?;
        device
            .write_all(&zeros)
            .context("Failed to wipe device footer")?;
    }

    device.flush().context("Failed to flush device")?;

    Ok(())
}

fn calculate_checksum(path: &Path, size: u64) -> Result<String> {
    use sha2::{Digest, Sha256};

    let mut file = File::open(path).context("Failed to open file for checksum")?;

    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024]; // 1MB buffer
    let mut total_read = 0u64;

    while total_read < size {
        let to_read = std::cmp::min(buffer.len(), (size - total_read) as usize);
        let bytes_read = file
            .read(&mut buffer[..to_read])
            .context("Failed to read file for checksum")?;

        if bytes_read == 0 {
            break;
        }

        hasher.update(&buffer[..bytes_read]);
        total_read += bytes_read as u64;
    }

    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    fn device(path: &Path, removable: bool, size_bytes: u64) -> UsbDevice {
        UsbDevice {
            path: path.to_path_buf(),
            name: "test target".to_string(),
            size_bytes,
            size_display: String::new(),
            filesystem: None,
            vendor: None,
            model: None,
            is_removable: removable,
            is_mounted: false,
            mount_points: Vec::new(),
            partitions: Vec::new(),
        }
    }

    #[tokio::test]
    async fn public_write_and_erase_refuse_nonremovable_media_before_io() {
        let writer = UsbWriter::new(Output::new("never".to_string(), false));
        let target = device(Path::new("/dev/example"), false, 1_000_000);
        assert!(
            writer
                .write_iso(Path::new("/missing.iso"), &target, false)
                .await
                .is_err()
        );
        assert!(writer.erase_device(&target, "vfat").await.is_err());

        let protected = device(Path::new("/dev/sda"), true, 1_000_000);
        assert!(
            writer
                .write_iso(Path::new("/missing.iso"), &protected, false)
                .await
                .is_err()
        );
        assert!(writer.erase_device(&protected, "vfat").await.is_err());
    }

    #[test]
    fn blocking_iso_writer_copies_bytes_and_observes_cancellation() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let iso = temp.path().join("image.iso");
        let target = temp.path().join("target-device");
        std::fs::write(&iso, b"verified ISO payload").expect("write ISO fixture");
        std::fs::write(&target, []).expect("create target fixture");
        let (sender, mut receiver) = mpsc::channel(2);
        let written = Arc::new(AtomicU64::new(0));
        write_iso_blocking(
            &iso,
            &target,
            Arc::clone(&written),
            Arc::new(AtomicBool::new(false)),
            sender,
        )
        .expect("copy ISO bytes");
        assert_eq!(written.load(Ordering::Relaxed), 20);
        assert_eq!(
            std::fs::read(&target).expect("read target fixture"),
            b"verified ISO payload"
        );
        assert!(matches!(
            receiver.try_recv(),
            Ok(ProgressUpdate::Progress { bytes: 20 })
        ));

        let (sender, _receiver) = mpsc::channel(1);
        assert!(
            write_iso_blocking(
                &iso,
                &target,
                Arc::new(AtomicU64::new(0)),
                Arc::new(AtomicBool::new(true)),
                sender,
            )
            .is_err()
        );
    }

    #[test]
    fn header_wipe_clears_both_ends_and_checksum_hashes_requested_bytes() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let target = temp.path().join("device.img");
        let contents = vec![0xA5; 3 * 1024 * 1024];
        std::fs::write(&target, contents).expect("write disk fixture");
        wipe_device_headers(&target, 3 * 1024 * 1024).expect("wipe partition headers");
        let wiped = std::fs::read(&target).expect("read wiped fixture");
        assert!(wiped[..1024 * 1024].iter().all(|byte| *byte == 0));
        assert!(
            wiped[1024 * 1024..2 * 1024 * 1024]
                .iter()
                .all(|byte| *byte == 0xA5)
        );
        assert!(wiped[2 * 1024 * 1024..].iter().all(|byte| *byte == 0));

        let checksum_file = temp.path().join("checksum.txt");
        std::fs::write(&checksum_file, b"abc-extra").expect("write checksum fixture");
        assert_eq!(
            calculate_checksum(&checksum_file, 3).expect("calculate checksum"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn transfer_formatters_cover_sizes_speeds_and_durations() {
        let output =
            Output::new("never".into(), false).with_format(crate::ui::output::OutputFormat::Table);
        assert_eq!(output.format_size(512), "512 bytes");
        assert_eq!(output.format_size(1024), "1 kilobyte");
        assert_eq!(output.format_size(1024 * 1024), "1 megabyte");
        assert_eq!(output.format_rate(512.0), "512 bytes per second");
        assert_eq!(output.format_rate(2048.0), "2 kilobytes per second");
        assert_eq!(
            output.format_rate(2.0 * 1024.0 * 1024.0),
            "2 megabytes per second"
        );
        assert_eq!(
            output.format_rate(2.0 * 1024.0 * 1024.0 * 1024.0),
            "2 gigabytes per second"
        );
        assert_eq!(
            output.format_duration(Duration::from_secs(59)),
            "59 seconds"
        );
        assert_eq!(output.format_duration(Duration::from_secs(60)), "1 minute");
        assert_eq!(output.format_duration(Duration::from_secs(3600)), "1 hour");
    }
}
