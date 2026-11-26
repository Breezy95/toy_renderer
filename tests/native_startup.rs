#![cfg(not(target_arch = "wasm32"))]

use std::{
    io::Read,
    process::{Command, ExitStatus, Stdio},
    thread,
    time::Duration,
};

use wait_timeout::ChildExt;

fn smoke_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_toy_renderer"));
    command
        .arg("--smoke-test")
        .env("RUST_LOG", "info")
        .env("TOY_RENDERER_SMOKE_FRAMES", "3")
        .env_remove("TOY_RENDERER_MSAA")
        .env_remove("WAYLAND_DEBUG")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn capture_output(mut stream: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn run_smoke(mut command: Command) -> (ExitStatus, String, String) {
    let mut child = command
        .spawn()
        .expect("Unable to start the native executable");
    let stdout = capture_output(child.stdout.take().unwrap());
    let stderr = capture_output(child.stderr.take().unwrap());
    let status = child.wait_timeout(Duration::from_secs(25)).unwrap();
    if status.is_none() {
        child.kill().unwrap();
    }
    let final_status = child.wait().unwrap();
    let stdout = stdout.join().unwrap();
    let stderr = stderr.join().unwrap();
    assert!(
        status.is_some(),
        "Native startup exceeded 25 seconds.\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    (final_status, stdout, stderr)
}

#[test]
#[ignore = "Requires a desktop display and graphics adapter"]
fn native_window_presents_three_frames() {
    let (status, stdout, stderr) = run_smoke(smoke_command());
    assert!(
        status.success(),
        "Native startup failed: {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("Native smoke test passed: presented 3 frames"),
        "Native startup exited without confirming presentation.\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}

#[test]
#[ignore = "Requires a desktop display and 4x MSAA-capable graphics adapter"]
fn native_window_presents_with_four_sample_msaa() {
    let mut command = smoke_command();
    command.env("TOY_RENDERER_MSAA", "4");
    let (status, stdout, stderr) = run_smoke(command);
    assert!(
        status.success(),
        "4x MSAA startup failed: {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("Native smoke test passed: presented 3 frames"));
    assert!(
        stderr.contains("4x MSAA enabled"),
        "4x MSAA was not activated:\n{stderr}"
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "Requires an X11 desktop display and Vulkan adapter"]
fn native_x11_window_presents_six_hundred_frames() {
    let mut command = smoke_command();
    command
        .env("TOY_RENDERER_WINDOW_SYSTEM", "x11")
        .env("TOY_RENDERER_SMOKE_FRAMES", "600");
    let (status, stdout, stderr) = run_smoke(command);
    assert!(
        status.success(),
        "X11 sustained rendering failed: {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("Native smoke test passed: presented 600 frames"),
        "X11 exited before completing sustained presentation.\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "Exercises Linux native window-system startup"]
fn native_startup_reports_failure_without_a_display() {
    let mut command = smoke_command();
    command
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET");
    let (status, stdout, stderr) = run_smoke(command);
    assert!(
        !status.success(),
        "Startup without a display unexpectedly succeeded.\n{stdout}\n{stderr}"
    );
    assert!(!stdout.contains("Native smoke test passed"));
    assert!(
        !stderr.is_empty(),
        "Failed startup should report a diagnostic"
    );
}
