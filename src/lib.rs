#![allow(clippy::too_many_arguments)]
#![allow(clippy::large_enum_variant)]
#![allow(clippy::module_inception)]

#[path = "binaries/mod.rs"]
pub mod binary;
#[path = "caches/mod.rs"]
pub mod cache;
pub mod commands;
pub mod common;
#[path = "cores/mod.rs"]
pub mod core;
pub(crate) mod data;
#[path = "doctors/mod.rs"]
pub mod doctor;
pub mod format;
pub mod history;
#[path = "isos/mod.rs"]
pub mod iso;
pub mod languages;
pub mod managers;
#[path = "profiles/mod.rs"]
pub mod profile;
#[path = "recoveries/mod.rs"]
pub mod recovery;
pub mod repos;
pub mod shell;
pub mod tools;
pub mod ui;
pub mod update;
#[path = "usbs/mod.rs"]
pub mod usb;
pub mod utils;

#[cfg(test)]
pub(crate) mod test_support;
