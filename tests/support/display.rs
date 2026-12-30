use std::{fs, process::Command};
// Bind the disposable service's sole X server by kernel process handle.
// Do not use display numbers or a process-name-wide signal.
pub fn fixture_display(service: &std::process::Child) -> std::os::fd::OwnedFd {
    let root = std::fs::canonicalize(format!("/proc/{}/exe", service.id())).unwrap();
    let prefix = root.parent().unwrap().parent().unwrap().join("native");
    fixture_child(service, &bdesk::package::xvfb(&prefix))
}
pub fn fixture_child(
    service: &std::process::Child,
    path: &std::path::Path,
) -> std::os::fd::OwnedFd {
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    // Linux comm truncates the longer registry name. Verify the exact executable below.
    let name = path.file_name().unwrap().to_str().unwrap();
    let out = Command::new("/usr/bin/pgrep")
        .args([
            "-P",
            &service.id().to_string(),
            "-x",
            &name[..name.len().min(15)],
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let pid = String::from_utf8(out.stdout)
        .unwrap()
        .trim()
        .parse::<i32>()
        .unwrap();
    let fd = pidfd_open(Pid::from_raw(pid).unwrap(), PidfdFlags::empty()).unwrap();
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    assert_eq!(
        stat.split_whitespace()
            .nth(3)
            .unwrap()
            .parse::<u32>()
            .unwrap(),
        service.id()
    );
    assert_eq!(
        fs::read_link(format!("/proc/{pid}/exe")).unwrap(),
        fs::canonicalize(path).unwrap()
    );
    fd
}
pub fn end_fixture_display(service: &std::process::Child) {
    use rustix::process::{Signal, pidfd_send_signal};
    pidfd_send_signal(fixture_display(service), Signal::TERM).unwrap();
}
