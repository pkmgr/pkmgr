use super::{UsbDevice, UsbPartition};
#[cfg(any(
    target_os = "macos",
    not(any(target_os = "linux", target_os = "windows"))
))]
use anyhow::bail;
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct DeviceDetector;

impl DeviceDetector {
    pub fn new() -> Self {
        Self {}
    }

    /// List all USB devices that are safe to use
    pub fn list_usb_devices(&self) -> Result<Vec<UsbDevice>> {
        #[cfg(target_os = "linux")]
        return self.list_usb_devices_linux();

        #[cfg(target_os = "macos")]
        return self.list_usb_devices_macos();

        #[cfg(target_os = "windows")]
        return self.list_usb_devices_windows();

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.usbs.device.usb.device.detection.not.supported.on.this.platform"
            )
        );
    }

    #[cfg(target_os = "linux")]
    fn list_usb_devices_linux(&self) -> Result<Vec<UsbDevice>> {
        let mut devices = Vec::new();

        // Read block devices from /sys/block
        let block_dir = Path::new("/sys/block");
        for entry in fs::read_dir(block_dir)? {
            let entry = entry?;
            let device_name = entry.file_name();
            let device_name = device_name.to_string_lossy();

            // Skip non-USB devices
            if device_name.starts_with("loop")
                || device_name.starts_with("dm-")
                || device_name.starts_with("md")
                || device_name.starts_with("ram")
            {
                continue;
            }

            let device_path = entry.path();

            // Check if device is removable
            let removable_path = device_path.join("removable");
            if let Ok(removable) = fs::read_to_string(&removable_path) {
                if !is_removable_value(&removable) {
                    continue; // Not removable, skip
                }
            } else {
                continue; // Can't determine if removable, skip for safety
            }

            // Get device info
            let dev_path = PathBuf::from(format!("/dev/{}", device_name));

            // Check if it's actually a USB device
            if !self.is_usb_device_linux(&device_path)? {
                continue;
            }

            // Get device size
            let size_path = device_path.join("size");
            let size_blocks: u64 = fs::read_to_string(&size_path)?.trim().parse().unwrap_or(0);
            let Some(size_bytes) = size_blocks.checked_mul(512) else {
                continue;
            };

            // Skip devices that are too small or too large (likely not USB sticks)
            if !(1_000_000_000..=2_000_000_000_000).contains(&size_bytes) {
                continue; // Less than 1GB or more than 2TB
            }

            // Get vendor and model
            let vendor = fs::read_to_string(device_path.join("device/vendor"))
                .ok()
                .map(|s| s.trim().to_string());

            let model = fs::read_to_string(device_path.join("device/model"))
                .ok()
                .map(|s| s.trim().to_string());

            // Get filesystem and mount info using lsblk
            let (filesystem, is_mounted, mount_points) = self.get_device_info_lsblk(&dev_path)?;

            // Get partitions
            let partitions = self.get_partitions_linux(&dev_path)?;

            let device = UsbDevice {
                path: dev_path,
                name: format!(
                    "{} {}",
                    vendor.as_ref().unwrap_or(&"Unknown".to_string()),
                    model.as_ref().unwrap_or(&device_name.to_string())
                ),
                size_bytes,
                size_display: format_size(size_bytes),
                filesystem,
                vendor,
                model,
                is_removable: true,
                is_mounted,
                mount_points,
                partitions,
            };

            devices.push(device);
        }

        Ok(devices)
    }

    #[cfg(target_os = "linux")]
    fn is_usb_device_linux(&self, device_path: &Path) -> Result<bool> {
        // Check if the device is connected via USB by traversing the sysfs tree
        let mut current = device_path.to_path_buf();

        for _ in 0..10 {
            // Limit traversal depth
            if current.join("subsystem").exists()
                && let Ok(subsystem) = fs::read_link(current.join("subsystem"))
                && subsystem.to_string_lossy().contains("usb")
            {
                return Ok(true);
            }

            // Move up to parent device
            current = match current.parent() {
                Some(parent) if parent != Path::new("/sys") => parent.to_path_buf(),
                _ => break,
            };
        }

        Ok(false)
    }

    #[cfg(target_os = "linux")]
    fn get_device_info_lsblk(
        &self,
        device_path: &Path,
    ) -> Result<(Option<String>, bool, Vec<PathBuf>)> {
        let output = Command::new("lsblk")
            .arg("-J") // JSON output
            .arg("-o")
            .arg("NAME,FSTYPE,MOUNTPOINT")
            .arg(device_path)
            .output()?;

        if !output.status.success() {
            return Ok((None, false, Vec::new()));
        }

        let json_str = String::from_utf8_lossy(&output.stdout);
        parse_lsblk_info(&json_str)
    }

    #[cfg(target_os = "linux")]
    fn get_partitions_linux(&self, device_path: &Path) -> Result<Vec<UsbPartition>> {
        let mut partitions = Vec::new();
        let device_name = device_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");

        // Look for partition devices
        for i in 1..=16 {
            let partition_path = PathBuf::from(format!("{}{}", device_path.display(), i));
            if !partition_path.exists() {
                // Try with 'p' separator (for nvme, mmc devices)
                let partition_path = PathBuf::from(format!("{}p{}", device_path.display(), i));
                if !partition_path.exists() {
                    continue;
                }
            }

            // Get partition info
            let (filesystem, _, mount_point) = self.get_device_info_lsblk(&partition_path)?;

            // Get partition size from sysfs
            let size_path = format!("/sys/block/{}/{}{}/size", device_name, device_name, i);
            let size_bytes = if let Ok(size_str) = fs::read_to_string(&size_path) {
                size_str.trim().parse::<u64>().unwrap_or(0) * 512
            } else {
                0
            };

            partitions.push(UsbPartition {
                path: partition_path,
                number: i as u32,
                size_bytes,
                filesystem,
                label: None, // Could be retrieved with blkid
                uuid: None,  // Could be retrieved with blkid
                mount_point: mount_point.first().cloned(),
            });
        }

        Ok(partitions)
    }

    #[cfg(target_os = "macos")]
    fn list_usb_devices_macos(&self) -> Result<Vec<UsbDevice>> {
        let mut devices = Vec::new();

        // Use diskutil to list devices
        let output = Command::new("diskutil")
            .arg("list")
            .arg("-plist")
            .output()?;

        if !output.status.success() {
            bail!(
                "{}",
                crate::common::i18n::text("domain.usbs.device.failed.to.list.disks.using.diskutil")
            );
        }

        // Parse diskutil output (simplified - would need proper plist parsing)
        let output_str = String::from_utf8_lossy(&output.stdout);

        // Get detailed info for each disk
        for disk_num in 0..20 {
            let disk_path = format!("/dev/disk{}", disk_num);
            if !Path::new(&disk_path).exists() {
                continue;
            }

            // Check if it's removable and external
            let info_output = Command::new("diskutil")
                .arg("info")
                .arg(&disk_path)
                .output()?;

            if !info_output.status.success() {
                continue;
            }

            let info_str = String::from_utf8_lossy(&info_output.stdout);

            // Check if removable and external
            if !diskutil_removable_media(&info_str) {
                continue;
            }

            // Extract device info from output
            let size_bytes = self.extract_size_from_diskutil(&info_str)?;
            let name = self.extract_name_from_diskutil(&info_str)?;

            let device = UsbDevice {
                path: PathBuf::from(disk_path),
                name,
                size_bytes,
                size_display: format_size(size_bytes),
                filesystem: None,
                vendor: None,
                model: None,
                is_removable: true,
                is_mounted: false,
                mount_points: Vec::new(),
                partitions: Vec::new(),
            };

            devices.push(device);
        }

        Ok(devices)
    }

    #[cfg(target_os = "macos")]
    fn extract_size_from_diskutil(&self, output: &str) -> Result<u64> {
        parse_diskutil_size(output)
    }

    #[cfg(target_os = "macos")]
    fn extract_name_from_diskutil(&self, output: &str) -> Result<String> {
        Ok(parse_diskutil_name(output))
    }

    #[cfg(target_os = "windows")]
    fn list_usb_devices_windows(&self) -> Result<Vec<UsbDevice>> {
        // Windows implementation would use WMI or PowerShell
        // For now, return empty list
        Ok(Vec::new())
    }

    /// Unmount a USB device
    pub fn unmount_device(&self, device: &UsbDevice) -> Result<()> {
        if !device.is_mounted {
            return Ok(());
        }

        #[cfg(target_os = "linux")]
        {
            for mount_point in &device.mount_points {
                Command::new("umount").arg(mount_point).status().context(
                    crate::common::i18n::text("domain.usbs.device.failed.to.unmount.device"),
                )?;
            }
        }

        #[cfg(target_os = "macos")]
        {
            Command::new("diskutil")
                .arg("unmountDisk")
                .arg(&device.path)
                .status()
                .context(crate::common::i18n::text(
                    "domain.usbs.device.failed.to.unmount.device",
                ))?;
        }

        Ok(())
    }

    /// Eject a USB device safely
    pub fn eject_device(&self, device: &UsbDevice) -> Result<()> {
        self.unmount_device(device)?;

        #[cfg(target_os = "linux")]
        {
            Command::new("eject")
                .arg(&device.path)
                .status()
                .context(crate::common::i18n::text(
                    "domain.usbs.device.failed.to.eject.device",
                ))?;
        }

        #[cfg(target_os = "macos")]
        {
            Command::new("diskutil")
                .arg("eject")
                .arg(&device.path)
                .status()
                .context(crate::common::i18n::text(
                    "domain.usbs.device.failed.to.eject.device",
                ))?;
        }

        Ok(())
    }
}

impl Default for DeviceDetector {
    fn default() -> Self {
        Self::new()
    }
}

fn is_removable_value(value: &str) -> bool {
    crate::core::boolean::is_truthy(value)
}

#[cfg(any(target_os = "macos", test))]
fn diskutil_removable_media(output: &str) -> bool {
    output.lines().any(|line| {
        line.split_once(':').is_some_and(|(key, value)| {
            key.trim().eq_ignore_ascii_case("Removable Media")
                && crate::core::boolean::is_truthy(value)
        })
    })
}

#[cfg(any(target_os = "macos", test))]
fn parse_diskutil_size(output: &str) -> Result<u64> {
    for line in output.lines() {
        if let Some((_, value)) = line.split_once("Disk Size:")
            && let Some((_, bytes)) = value.split_once('(')
            && let Some(bytes) = bytes.strip_suffix(" Bytes)")
        {
            return bytes.trim().parse().context(crate::common::i18n::text(
                "domain.usbs.device.failed.to.parse.disk.size",
            ));
        }
    }
    Ok(0)
}

#[cfg(any(target_os = "macos", test))]
fn parse_diskutil_name(output: &str) -> String {
    output
        .lines()
        .find_map(|line| {
            line.split_once("Device / Media Name:")
                .map(|(_, name)| name.trim().to_string())
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Unknown Device".to_string())
}

#[cfg(target_os = "linux")]
fn parse_lsblk_info(json: &str) -> Result<(Option<String>, bool, Vec<PathBuf>)> {
    fn collect(
        node: &serde_json::Value,
        filesystem: &mut Option<String>,
        mounts: &mut Vec<PathBuf>,
    ) {
        if let Some(value) = node.get("fstype").and_then(serde_json::Value::as_str)
            && !value.is_empty()
            && filesystem.is_none()
        {
            *filesystem = Some(value.to_string());
        }
        if let Some(value) = node.get("mountpoint").and_then(serde_json::Value::as_str)
            && !value.is_empty()
        {
            mounts.push(PathBuf::from(value));
        }
        if let Some(children) = node.get("children").and_then(serde_json::Value::as_array) {
            for child in children {
                collect(child, filesystem, mounts);
            }
        }
    }

    let value: serde_json::Value = serde_json::from_str(json).context(
        crate::common::i18n::text("domain.usbs.device.failed.to.parse.lsblk.json"),
    )?;
    let mut filesystem = None;
    let mut mount_points = Vec::new();
    if let Some(devices) = value
        .get("blockdevices")
        .and_then(serde_json::Value::as_array)
    {
        for device in devices {
            collect(device, &mut filesystem, &mut mount_points);
        }
    }
    let is_mounted = !mount_points.is_empty();
    Ok((filesystem, is_mounted, mount_points))
}

fn format_size(bytes: u64) -> String {
    crate::format::size(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diskutil_parsers_extract_size_and_media_name_with_safe_fallbacks() {
        let output = "Device / Media Name: SanDisk Ultra
Disk Size: 32.0 GB (32010928128 Bytes)
";
        assert_eq!(parse_diskutil_name(output), "SanDisk Ultra");
        assert_eq!(
            parse_diskutil_size(output).expect("disk size"),
            32_010_928_128
        );
        assert_eq!(parse_diskutil_name("unrecognized output"), "Unknown Device");
        assert_eq!(
            parse_diskutil_size("unrecognized output").expect("missing size"),
            0
        );
        assert!(parse_diskutil_size("Disk Size: invalid (bad Bytes)").is_err());
    }

    #[test]
    fn removable_device_sources_use_shared_boolean_words() {
        assert!(is_removable_value("  YES  "));
        assert!(!is_removable_value("none"));
        assert!(!is_removable_value("unknown"));
        assert!(diskutil_removable_media("Removable Media: aye\n"));
        assert!(!diskutil_removable_media("Removable Media: no\n"));
        assert!(!diskutil_removable_media("Removable Media: unknown\n"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn lsblk_json_parser_collects_filesystems_and_nested_mounts() {
        let json = r#"{"blockdevices":[{"name":"sdb","fstype":null,"mountpoint":null,"children":[{"name":"sdb1","fstype":"vfat","mountpoint":"/media/usb"}]}]}"#;
        let (filesystem, mounted, paths) = parse_lsblk_info(json).expect("valid lsblk JSON");
        assert_eq!(filesystem.as_deref(), Some("vfat"));
        assert!(mounted);
        assert_eq!(paths, [PathBuf::from("/media/usb")]);
        assert!(parse_lsblk_info("not JSON").is_err());
    }

    #[test]
    fn device_size_uses_binary_units_and_handles_bytes() {
        assert_eq!(format_size(512), "512 bytes");
        assert_eq!(format_size(1024), "1 kilobyte");
        assert_eq!(format_size(1_073_741_824), "1 gigabyte");
    }
}
