use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub mod device;
pub mod wizard;
pub mod writer;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsbDevice {
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
    pub size_display: String,
    pub filesystem: Option<String>,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub is_removable: bool,
    pub is_mounted: bool,
    pub mount_points: Vec<PathBuf>,
    pub partitions: Vec<UsbPartition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsbPartition {
    pub path: PathBuf,
    pub number: u32,
    pub size_bytes: u64,
    pub filesystem: Option<String>,
    pub label: Option<String>,
    pub uuid: Option<String>,
    pub mount_point: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub enum UsbOperation {
    WriteSingle { iso_path: PathBuf, device: PathBuf },
    Erase { device: PathBuf },
}

impl UsbDevice {
    pub fn size_gb(&self) -> f64 {
        self.size_bytes as f64 / 1_000_000_000.0
    }

    pub fn is_suitable_for_single_iso(&self) -> bool {
        self.is_removable && self.size_gb() >= 4.0
    }

    pub fn format_size(&self) -> String {
        crate::format::size(self.size_bytes)
    }
}

/// Check if a device is safe to use for USB operations
pub fn is_device_safe(device_path: &Path) -> Result<bool> {
    // Never allow operations on these devices
    let forbidden_patterns = vec![
        "/dev/sda",  // Usually system disk
        "/dev/nvme", // NVMe drives
        "/dev/md",   // RAID arrays
        "/dev/dm",   // Device mapper (LVM)
        "/dev/loop", // Loop devices
    ];

    let path_str = device_path.to_string_lossy();
    for pattern in forbidden_patterns {
        if path_str.starts_with(pattern) {
            return Ok(false);
        }
    }

    // Confirm the path still identifies a device detected as removable media.
    let devices = device::DeviceDetector::new().list_usb_devices()?;
    Ok(devices
        .iter()
        .any(|device| device.path == device_path && device.is_removable))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(size_bytes: u64, is_removable: bool) -> UsbDevice {
        UsbDevice {
            path: PathBuf::from("/dev/test-device"),
            name: "Test USB".to_string(),
            size_bytes,
            size_display: String::new(),
            filesystem: None,
            vendor: None,
            model: None,
            is_removable,
            is_mounted: false,
            mount_points: Vec::new(),
            partitions: Vec::new(),
        }
    }

    #[test]
    fn usb_capacity_and_removability_control_single_iso_suitability() {
        assert!(!device(3_999_999_999, true).is_suitable_for_single_iso());
        assert!(device(4_000_000_000, true).is_suitable_for_single_iso());
        assert!(!device(8_000_000_000, false).is_suitable_for_single_iso());
    }

    #[test]
    fn usb_capacity_displays_human_binary_sizes() {
        assert_eq!(device(750_000_000, true).format_size(), "715.3 megabytes");
        assert_eq!(device(8_000_000_000, true).format_size(), "7.5 gigabytes");
    }

    #[test]
    fn unsafe_system_device_prefixes_are_always_rejected() {
        for path in [
            "/dev/sda",
            "/dev/sda1",
            "/dev/nvme0n1",
            "/dev/md0",
            "/dev/dm-0",
            "/dev/loop0",
        ] {
            assert!(
                !is_device_safe(Path::new(path)).expect("safety check"),
                "{path}"
            );
        }
    }
}
