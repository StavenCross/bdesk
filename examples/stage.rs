//! Build one local version directory from a clean, already compiled revision.
use std::{fs, path::Path, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn refuses_unpinned_inputs_and_existing_destinations() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("fake.rpm");
    fs::write(&path, b"untrusted").unwrap();
    assert!(verify_rpm(&path, "0000").is_err());
    assert!(publish(tempfile::tempdir_in(temp.path()).unwrap(), temp.path()).is_err());
    assert!(path.exists());
}

#[test]
fn package_manifest_rejects_links_and_records_relative_names() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("version"), b"abc").unwrap();
    let text = manifest(dir).unwrap();
    assert_eq!(
        text,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  version\n"
    );
    std::os::unix::fs::symlink("version", dir.join("link")).unwrap();
    assert!(manifest(dir).is_err());
}

use sha2::{Digest, Sha256};
use std::io::Seek;
const PACKAGES: [(&str, &str); 5] = [
    (
        "xorg-x11-server-Xvfb-21.1.26-1.fc45.x86_64.rpm",
        "8622edecc6ff0084e4f13e631db07cedb9ba902375e2f64f969e7244417a5a34",
    ),
    (
        "xorg-x11-server-common-21.1.26-1.fc45.x86_64.rpm",
        "1706e06e9594c1f0b3550e64963a85eb9ace5f3279eab482a8373301fba9b7a7",
    ),
    (
        "openbox-3.6.1-32.fc45.x86_64.rpm",
        "7bccecbf392f346863cadaf2baae7faef4bbf790b39552826a5ca4e49e564c1f",
    ),
    (
        "openbox-libs-3.6.1-32.fc45.x86_64.rpm",
        "13585c557acb268d5e3a89164022b9c055b57213c7aae1ebe8327501a6b34797",
    ),
    (
        "imlib2-1.12.5-4.fc45.x86_64.rpm",
        "fcfccb19ecaedd21ff31167e370a0d0bca14bb9dee98cfa80bd417d7a384c372",
    ),
];

fn digest(file: &Path) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(file)?)))
}
fn verify_rpm(file: &Path, hash: &str) -> Result<()> {
    if digest(file)? != hash
        || !Command::new("/usr/bin/rpmkeys")
            .arg("-K")
            .arg(file)
            .output()?
            .status
            .success()
    {
        return Err("unverified dependency".into());
    }
    Ok(())
}
fn native_packages(source: &Path, out: &Path) -> Result<()> {
    let scratch = tempfile::tempdir()?;
    for (name, hash) in PACKAGES {
        let package = scratch.path().join(name);
        fs::copy(source.join(name), &package)?;
        verify_rpm(&package, hash)?;
        // cpio may close its pipe at the trailer before rpm2cpio writes the
        // last padding. Finish conversion first so either failure is genuine.
        let mut archive = tempfile::tempfile_in(scratch.path())?;
        if !Command::new("/usr/bin/rpm2cpio")
            .arg(package)
            .stdout(archive.try_clone()?)
            .status()?
            .success()
        {
            return Err("rpm conversion".into());
        }
        archive.rewind()?;
        if !Command::new("/usr/bin/cpio")
            .args(["-idm", "--quiet", "--no-absolute-filenames"])
            .current_dir(scratch.path())
            .stdin(archive)
            .status()?
            .success()
        {
            return Err("rpm extraction".into());
        }
    }
    for p in [
        "usr/bin/openbox",
        "usr/bin/Xvfb",
        "usr/share/doc/xorg-x11-server-common/COPYING",
        "usr/lib64/libobrender.so.32",
        "usr/lib64/libobt.so.2",
        "usr/lib64/libImlib2.so.1",
        "usr/share/themes/Clearlooks/openbox-3/themerc",
        "etc/xdg/openbox/rc.xml",
        "etc/xdg/openbox/menu.xml",
        "usr/share/doc/openbox/COPYING",
        "usr/share/doc/openbox-libs/COPYING",
        "usr/share/licenses/imlib2/COPYING",
    ] {
        let dest = out.join(p);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(scratch.path().join(p), dest)?;
    }
    Ok(())
}
fn manifest(root: &Path) -> Result<String> {
    let mut paths = vec![root.to_path_buf()];
    let mut lines = vec![];
    while let Some(dir) = paths.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                paths.push(path);
                continue;
            }
            if !kind.is_file() {
                return Err("unexpected file type".into());
            }
            let name = path.strip_prefix(root)?.to_str().ok_or("filename")?;
            if name.contains(['\n', '\r', '\\']) {
                return Err("invalid name".into());
            }
            lines.push(format!("{}  {name}\n", digest(&path)?));
        }
    }
    lines.sort();
    Ok(lines.concat())
}
fn publish(temp: tempfile::TempDir, dest: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, temp.path(), CWD, dest, RenameFlags::NOREPLACE)?;
    Ok(())
}

fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git").args(args).output()?;
    if !output.status.success() {
        return Err("git status".into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
fn main() -> Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [rpm, base] = args.as_slice() else {
        return Err("expected RPM directory and existing release parent".into());
    };
    let base = Path::new(base).canonicalize()?;
    if base.starts_with(std::env::current_dir()?) || !git(&["status", "--porcelain"])?.is_empty() {
        return Err("require clean tree and external output".into());
    }
    let rev = git(&["rev-parse", "HEAD"])?;
    let version = env!("CARGO_PKG_VERSION");
    let name = format!("{version}-{}", &rev[..12]);
    let dest = base.join(&name);
    if dest.try_exists()? {
        return Err("already staged".into());
    }
    let stage = tempfile::tempdir_in(&base)?;
    let root = stage.path();
    fs::create_dir(root.join("bin"))?;
    resources(root)?;
    let binary = root.join("bin/bdesk");
    fs::copy("target/release/bdesk", &binary)?;
    let output = Command::new(binary)
        .arg("version")
        .current_dir(root)
        .output()?;
    let v: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    if !output.status.success()
        || v["data"]["packaged"] != true
        || v["data"]["revision"] != rev
        || v["data"]["version"] != version
    {
        return Err("rebuild packaged binary from current revision".into());
    }
    native_packages(Path::new(&rpm), &root.join("native"))?;
    let node = Path::new(&rpm).join("node-v22.23.4-linux-x64.tar.xz");
    if digest(&node)? != "1805bcd35e6815559bd2eb97db438d3fdb0eb3a5e6a977b7c1badca76337e9ce"
        || !Command::new("/usr/bin/tar")
            .arg("-xJf")
            .arg(node)
            .current_dir(root)
            .args([
                "--strip-components=1",
                "--no-same-owner",
                "node-v22.23.4-linux-x64/bin/node",
                "node-v22.23.4-linux-x64/LICENSE",
            ])
            .status()?
            .success()
    {
        return Err("Node runtime verification or extraction failed".into());
    }
    fs::rename(root.join("LICENSE"), root.join("LICENSE-node"))?;
    for name in ["LICENSE", "THIRD_PARTY_NOTICES.md"] {
        fs::copy(name, root.join(name))?;
    }
    let provider = root.join("provider");
    fs::create_dir(&provider)?;
    for path in ["provider/package.json", "provider/package-lock.json"] {
        fs::copy(path, root.join(path))?;
    }
    let npm_home = tempfile::tempdir()?;
    let cache = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("home")?).join(".npm");
    if !Command::new("/usr/bin/npm")
        .env_clear()
        .env("HOME", npm_home.path())
        .env("PATH", "/usr/bin:/bin")
        .env("npm_config_cache", cache)
        .current_dir(&provider)
        .args([
            "ci",
            "--offline",
            "--ignore-scripts",
            "--no-audit",
            "--no-fund",
            "--no-bin-links",
        ])
        .status()?
        .success()
    {
        return Err("locked provider missing from local npm cache".into());
    }
    if !Command::new("/usr/bin/bash")
        .arg("extension/build.sh")
        .arg(&provider)
        .status()?
        .success()
    {
        return Err("pinned browser extension build failed".into());
    }
    fs::write(root.join("SHA256SUMS"), manifest(root)?)?;
    publish(stage, &dest)?;
    println!("{name}");
    Ok(())
}

fn resources(root: &Path) -> Result<()> {
    let example = "examples/hello-world";
    fs::create_dir_all(root.join(example))?;
    for name in ["recipe.json", "run"] {
        let path = Path::new(example).join(name);
        fs::copy(&path, root.join(&path))?;
    }
    let skill = "skills/bdesk";
    fs::create_dir_all(root.join(skill).join("references"))?;
    for name in bdesk::skill::FILES {
        let file = Path::new(skill).join(name);
        fs::copy(Path::new("packaging").join(&file), root.join(&file))?;
    }
    fs::copy("packaging/bdesk.desktop", root.join("bdesk.desktop"))?;
    fs::copy(
        "packaging/bdesk-tray.desktop",
        root.join("bdesk-tray.desktop"),
    )?;
    fs::copy("assets/bdesk.png", root.join("bdesk.png"))?;
    Ok(())
}

#[test]
fn staged_usage_skill_is_covered_by_the_release_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    resources(root).unwrap();
    let skill = "skills/bdesk/SKILL.md";
    let before = manifest(root).unwrap();
    assert!(before.contains("examples/hello-world/recipe.json"));
    assert!(before.contains("examples/hello-world/run"));
    assert!(
        before
            .lines()
            .any(|line| line.ends_with(&format!("  {skill}")))
    );
    let core = fs::read_to_string(root.join(skill)).unwrap();
    for name in &bdesk::skill::FILES[1..] {
        assert!(core.contains(&format!("]({name})")));
        assert!(before.contains(&format!("  skills/bdesk/{name}\n")));
    }
    let path = root.join(skill);
    assert_eq!(
        fs::read(&path).unwrap(),
        fs::read(Path::new("packaging").join(skill)).unwrap()
    );
    fs::write(path, b"changed").unwrap();
    assert_ne!(manifest(root).unwrap(), before);
}
