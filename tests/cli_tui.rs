#[cfg(unix)]
mod common;

#[cfg(unix)]
#[test]
fn about_menu_runs_in_an_interactive_terminal() {
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let temp = common::project_tempdir();

    let mut master_fd = -1;
    let mut slave_fd = -1;
    let window = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let result = unsafe {
        libc::openpty(
            &mut master_fd,
            &mut slave_fd,
            std::ptr::null_mut(),
            std::ptr::null(),
            &window,
        )
    };
    assert_eq!(result, 0, "open pseudo-terminal");

    let mut master = unsafe { std::fs::File::from_raw_fd(master_fd) };
    let flags = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_GETFL) };
    assert!(flags >= 0, "read pseudo-terminal flags");
    let result =
        unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) };
    assert_eq!(result, 0, "make pseudo-terminal nonblocking");
    let slave = unsafe { std::fs::File::from_raw_fd(slave_fd) };
    let mut child = Command::new(env!("CARGO_BIN_EXE_pkmgr"))
        .args(["--ui", "tui", "about"])
        .env("HOME", temp.path())
        .env("XDG_CONFIG_HOME", temp.path().join("config"))
        .env("XDG_DATA_HOME", temp.path().join("data"))
        .env("XDG_CACHE_HOME", temp.path().join("cache"))
        .env("TERM", "xterm-256color")
        .env_remove("CI")
        .env_remove("NO_COLOR")
        .stdin(Stdio::from(slave.try_clone().expect("clone TUI stdin")))
        .stdout(Stdio::from(slave.try_clone().expect("clone TUI stdout")))
        .stderr(Stdio::from(slave))
        .spawn()
        .expect("start pkmgr TUI");

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut captured = Vec::new();
    let mut selection_sent = false;
    let status = loop {
        let mut buffer = [0_u8; 1024];
        match master.read(&mut buffer) {
            Ok(0) => {}
            Ok(length) => {
                captured.extend_from_slice(&buffer[..length]);
                if !selection_sent
                    && String::from_utf8_lossy(&captured).contains("Licenses / Credits")
                {
                    master.write_all(b"\n").expect("select default About item");
                    selection_sent = true;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) if error.raw_os_error() == Some(libc::EIO) => {}
            Err(error) => panic!("read TUI output: {error}"),
        }
        if let Some(status) = child.try_wait().expect("poll TUI process") {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill().expect("stop a stuck TUI smoke test");
            let _ = child.wait();
            panic!("TUI About menu did not render and exit after selection");
        }
        std::thread::sleep(Duration::from_millis(20));
    };

    assert!(status.success(), "TUI About exited with {status}");
    assert!(selection_sent, "TUI menu was not rendered to the terminal");
    let screen = String::from_utf8_lossy(&captured);
    assert!(
        screen.contains("Licenses / Credits"),
        "TUI menu was not present in terminal output: {screen}"
    );
}
