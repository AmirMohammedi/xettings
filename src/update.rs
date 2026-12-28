//! Puts a newer version from GitHub in place of this one.
use crate::sys::{self, Res};
use gtk::glib;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Only the ready-made program updates itself. Who built it from source also does that for a new version.
pub fn possible() -> bool {
    option_env!("XETTINGS_READY").is_some() && Path::new(&sys::app_file()) == glib::user_data_dir().join("xettings/xettings")
}

fn folder() -> PathBuf {
    glib::user_cache_dir().join("xettings-update")
}

pub fn tidy() {
    let _ = std::fs::remove_dir_all(folder());
}

/// Is this the file that the line from sha256sum is about?
pub fn same(file: &[u8], line: &str) -> bool {
    let want = line.split_whitespace().next().unwrap_or("");
    want.len() == 64 && glib::compute_checksum_for_data(glib::ChecksumType::Sha256, file).is_some_and(|sum| sum == want.to_lowercase())
}

/// Download a version, check it and unpack it. Gives the folder with the installer.
pub fn fetch(version: &str) -> Res<PathBuf> {
    let made = unpack(version);
    if made.is_err() { tidy() }
    made
}

fn unpack(version: &str) -> Res<PathBuf> {
    let name = format!("xettings-{version}-{}", std::env::consts::ARCH);
    let from = format!("{}/releases/download/v{version}/{name}.tar.gz", env!("CARGO_PKG_REPOSITORY"));
    let (dir, no) = (folder(), |e: std::io::Error| format!("Couldn't save the download: {e}"));
    tidy();
    std::fs::create_dir_all(&dir).map_err(no)?;
    let (pack, sum) = (dir.join("new.tar.gz"), dir.join("new.sha256"));
    for (url, to) in [(format!("{from}.sha256"), &sum), (from, &pack)] {
        let o = sys::exec(&["curl", "-fsSL", "-m", "300", "--proto", "=https", "--proto-redir", "=https", "--max-filesize", "100M", "-o", &to.to_string_lossy(), &url], None, 310)?;
        if !o.ok {
            let gone = o.err.contains("404");
            return Err(if gone { "This version has no download for this computer" } else { "The download didn't work. Check your internet connection." }.into());
        }
    }
    if !same(&std::fs::read(&pack).map_err(no)?, &sys::read(&sum)) {
        return Err("The download is damaged, so it wasn't installed. Please try again.".into());
    }
    let o = sys::exec(&["tar", "-xzf", &pack.to_string_lossy(), "--no-same-owner", "-C", &dir.to_string_lossy()], None, 60)?;
    let new = dir.join(name);
    if !o.ok || !new.join("install.sh").is_file() || !new.join("bin/xettings").is_file() {
        return Err("The download couldn't be unpacked".into());
    }
    Ok(new)
}

/// Run the installer. When all goes well it stops this program and starts the new one, so this only comes back with an error.
/// For the same reason it writes to a file: nobody would be left to read a pipe.
pub fn install(new: &Path) -> Res<()> {
    let no = |e: std::io::Error| format!("Couldn't start the installer: {e}");
    let log = folder().join("log");
    let out = std::fs::File::create(&log).map_err(no)?;
    let done = Command::new("setsid").args(["--wait", "bash"]).arg(new.join("install.sh")).env("XETTINGS_UPDATE", "1").current_dir(new)
        .stdin(Stdio::null()).stderr(out.try_clone().map_err(no)?).stdout(out).status().map_err(no)?;
    let text = sys::read(&log);
    tidy();
    if done.success() {
        return Ok(());
    }
    Err(if ["dismissed", "Not authorized"].iter().any(|t| text.contains(t)) { "Cancelled, nothing was changed".into() }
        else { text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("The installer stopped").to_string() })
}
