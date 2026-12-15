use std::ffi::OsStr;
use std::ops::{Deref, DerefMut};

pub struct Command {
    inner: tokio::process::Command,
}

impl Command {
    pub fn new(program: impl AsRef<OsStr>) -> Self {
        let mut command = tokio::process::Command::new(program);
        command.kill_on_drop(true);
        Self { inner: command }
    }
}

impl Deref for Command {
    type Target = tokio::process::Command;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Command {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}
