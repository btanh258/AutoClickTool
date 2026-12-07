use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

pub const REPO: &str = "https://github.com/btanh258/AutoClickTool";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/btanh258/AutoClickTool/releases/latest";
const AGENT: &str = concat!("AutoClickTool/", env!("CARGO_PKG_VERSION"));
const EXE: &str = "AutoClickTool.exe";
const TRANSACTION_PREFIX: &str = ".autoclick-update-";
const MAX_DOWNLOAD: u64 = 128 * 1024 * 1024;

#[derive(Clone, serde::Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

#[derive(serde::Deserialize)]
pub struct Release {
    pub tag_name: String,
    assets: Vec<Asset>,
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let parts: Vec<_> = tag
        .trim_start_matches('v')
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<_, _>>()
        .ok()?;
    parts.try_into().ok()
}

pub fn check() -> Result<Option<Release>, Box<dyn std::error::Error>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .new_agent();
    let mut response = agent
        .get(API)
        .header("User-Agent", AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()?;
    let release: Release = response.body_mut().read_json()?;
    Ok(
        (version(&release.tag_name).ok_or("Phiên bản phát hành không hợp lệ.")?
            > version(VERSION).unwrap())
        .then_some(release),
    )
}

fn verified_download(release: &Release, to: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == EXE)
        .ok_or("Bản phát hành chưa có ứng dụng Windows.")?;
    let expected_url = format!("{REPO}/releases/download/{}/{EXE}", release.tag_name);
    let digest = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Bản phát hành thiếu SHA-256.")?;
    if asset.browser_download_url != expected_url || !(1..=MAX_DOWNLOAD).contains(&asset.size) {
        return Err("Thông tin tệp phát hành không hợp lệ.".into());
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .new_agent();
    let mut response = agent
        .get(&expected_url)
        .header("User-Agent", AGENT)
        .call()?;
    let mut body = response.body_mut().as_reader().take(asset.size + 1);
    let mut file = File::create(to)?;
    let mut hash = Sha256::new();
    let mut written = 0;
    let mut block = [0; 64 * 1024];
    loop {
        let count = body.read(&mut block)?;
        if count == 0 {
            break;
        }
        file.write_all(&block[..count])?;
        hash.update(&block[..count]);
        written += count as u64;
    }
    if written != asset.size || !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(digest) {
        return Err("Tệp tải về sai kích thước hoặc SHA-256.".into());
    }
    file.sync_all()?;
    Ok(())
}

pub struct PreparedUpdate(tempfile::TempDir);

pub fn download(release: &Release) -> Result<PreparedUpdate, String> {
    let run = || -> Result<_, Box<dyn std::error::Error>> {
        let current = std::env::current_exe()?.canonicalize()?;
        let dir = current.parent().ok_or("Không tìm thấy thư mục ứng dụng.")?;
        let work = tempfile::Builder::new()
            .prefix(TRANSACTION_PREFIX)
            .tempdir_in(dir)?;
        let payload = work.path().join("payload");
        fs::create_dir(&payload)?;
        verified_download(release, payload.join(current.file_name().unwrap()))?;
        fs::write(
            work.path().join("apply_update.ps1"),
            include_bytes!("../apply_update.ps1"),
        )?;
        Ok(PreparedUpdate(work))
    };
    run().map_err(|error| error.to_string())
}

impl PreparedUpdate {
    pub fn launch(self) -> io::Result<()> {
        // current_exe supplies standard Win32 paths, including spaces and Unicode.
        let current = std::env::current_exe()?;
        let work = self.0.path().join("apply_update.ps1");
        let helper = work.as_os_str().to_string_lossy();
        // Windows PowerShell -File does not understand the verbatim path prefix.
        let helper = if let Some(unc) = helper.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            helper.strip_prefix(r"\\?\").unwrap_or(&helper).to_owned()
        };
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &helper,
                "-PreviousExe",
            ])
            .arg(&current)
            .arg("-ExeName")
            .arg(current.file_name().unwrap())
            .arg("-ParentPid")
            .arg(std::process::id().to_string())
            .current_dir(current.parent().unwrap())
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let _ = self.0.keep();
        Ok(())
    }
}

pub fn acknowledge() {
    if let Some(work) = std::env::var_os("AUTOCLICKTOOL_UPDATE_WORK")
        && let Ok(work) = fs::canonicalize(work)
        && let Ok(exe) = std::env::current_exe().and_then(fs::canonicalize)
        && work.parent() == exe.parent()
        && work
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(TRANSACTION_PREFIX))
    {
        let _ = File::create(work.join("ready"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_numeric_and_exclude_prereleases() {
        assert!(version("v1.10.0") > version("v1.3.0"));
        assert_eq!(version("v1.10.0-beta"), None);
    }
}
