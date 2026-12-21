//! GitHub updates use Windows HTTPS and SHA-256, with a same-directory staged
//! executable and a recoverable replacement of the running image.
use serde::Deserialize;
use std::{
    env,
    fs::{File, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::GENERIC_WRITE,
        Networking::WinHttp::*,
        Security::Cryptography::*,
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_DELETE_ON_CLOSE, GetFileInformationByHandle, MoveFileW,
        },
    },
    core::w,
};

const API: &str = "https://api.github.com/repos/SOULX3X/shader-cache-cleaner/releases/latest";
const RELEASE: &str = "https://github.com/SOULX3X/shader-cache-cleaner/releases/download";
const EXE: &str = "shader-cache-cleaner.exe";
const CHECKSUM: &str = "shader-cache-cleaner.exe.sha256";
const MAX_EXE: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    browser_download_url: String,
    digest: Option<String>,
}
struct Update {
    version: String,
    bytes: Vec<u8>,
}

fn version(s: &str) -> Option<[u64; 3]> {
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next()?;
        if part.is_empty()
            || !part.bytes().all(|b| b.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

fn asset<'a>(release: &'a Release, name: &str, max: usize) -> Result<&'a Asset, String> {
    let expected = format!("{RELEASE}/{}/{name}", release.tag_name);
    let a = release
        .assets
        .iter()
        .find(|a| a.name == name)
        .ok_or_else(|| format!("Release is missing {name}."))?;
    if a.browser_download_url != expected || a.size == 0 || a.size > max {
        return Err(format!("Invalid release asset: {name}."));
    }
    Ok(a)
}

fn checksum(text: &[u8]) -> Option<String> {
    let mut fields = std::str::from_utf8(text).ok()?.split_whitespace();
    let hash = fields.next()?;
    if hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || fields.next()? != EXE
        || fields.next().is_some()
    {
        return None;
    }
    Some(hash.to_ascii_lowercase())
}

fn sha256(bytes: &[u8]) -> Result<String, String> {
    let mut algorithm = null_mut();
    let mut digest = [0u8; 32];
    // The provider and buffers stay alive for the synchronous hash operation.
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_SHA256_ALGORITHM, null(), 0) < 0 {
            return Err("Cannot initialize SHA-256.".into());
        }
        let result = BCryptHash(
            algorithm,
            null(),
            0,
            bytes.as_ptr(),
            bytes.len() as u32,
            digest.as_mut_ptr(),
            digest.len() as u32,
        );
        BCryptCloseAlgorithmProvider(algorithm, 0);
        if result < 0 {
            return Err("Cannot calculate SHA-256.".into());
        }
    }
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

struct Http(*mut std::ffi::c_void);
impl Http {
    fn new(handle: *mut std::ffi::c_void) -> io::Result<Self> {
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }
}
impl Drop for Http {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn ok(value: i32) -> io::Result<()> {
    if value == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn url_parts(url: &str) -> Option<(&str, &str)> {
    if !url.is_ascii()
        || url
            .bytes()
            .any(|b| b.is_ascii_control() || b == b' ' || b == b'\\' || b == b'#')
    {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (host, _) = rest.split_once('/')?;
    matches!(
        host,
        "api.github.com"
            | "github.com"
            | "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
    )
    .then_some((host, &rest[host.len()..]))
}

fn fetch(url: &str, limit: usize, redirects: bool) -> Result<Vec<u8>, String> {
    let response = (|| -> io::Result<Vec<u8>> {
        let session = Http::new(unsafe {
            WinHttpOpen(
                w!("ShaderCacheCleaner"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        })?;
        ok(unsafe { WinHttpSetTimeouts(session.0, 10000, 10000, 10000, 15000) })?;
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut url = url.to_owned();
        for _ in 0..4 {
            let (host, path) =
                url_parts(&url).ok_or_else(|| io::Error::other("Untrusted update URL"))?;
            let connection =
                Http::new(unsafe { WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0) })?;
            let request = Http::new(unsafe {
                WinHttpOpenRequest(
                    connection.0,
                    w!("GET"),
                    wide(path).as_ptr(),
                    null(),
                    null(),
                    null(),
                    WINHTTP_FLAG_SECURE,
                )
            })?;
            let headers = if host == "api.github.com" {
                w!("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n")
            } else {
                null()
            };
            unsafe {
                for (option, value) in [
                    (
                        WINHTTP_OPTION_REDIRECT_POLICY,
                        WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
                    ),
                    (
                        WINHTTP_OPTION_AUTOLOGON_POLICY,
                        WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
                    ),
                ] {
                    ok(WinHttpSetOption(
                        request.0,
                        option,
                        (&value as *const u32).cast(),
                        4,
                    ))?;
                }
                ok(WinHttpSendRequest(
                    request.0,
                    headers,
                    if headers.is_null() { 0 } else { u32::MAX },
                    null(),
                    0,
                    0,
                    0,
                ))?;
                ok(WinHttpReceiveResponse(request.0, null_mut()))?;
                let mut status = 0u32;
                let mut len = 4;
                ok(WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    (&mut status as *mut u32).cast(),
                    &mut len,
                    null_mut(),
                ))?;
                if matches!(status, 301 | 302 | 303 | 307 | 308) && redirects {
                    let mut location = vec![0u16; 16384];
                    let mut len = (location.len() * 2) as u32;
                    ok(WinHttpQueryHeaders(
                        request.0,
                        WINHTTP_QUERY_LOCATION,
                        null(),
                        location.as_mut_ptr().cast(),
                        &mut len,
                        null_mut(),
                    ))?;
                    url = String::from_utf16(&location[..len as usize / 2])
                        .map_err(io::Error::other)?;
                    if !url_parts(&url).is_some_and(|(h, _)| {
                        matches!(
                            h,
                            "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                        )
                    }) {
                        return Err(io::Error::other("Unexpected release download redirect"));
                    }
                    continue;
                }
                if status != 200 {
                    return Err(io::Error::other(format!("GitHub returned HTTP {status}")));
                }
                let mut bytes = Vec::new();
                let mut buffer = [0u8; 16384];
                loop {
                    if Instant::now() > deadline {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "Update download timed out",
                        ));
                    }
                    let mut count = 0;
                    ok(WinHttpReadData(
                        request.0,
                        buffer.as_mut_ptr().cast(),
                        buffer.len() as u32,
                        &mut count,
                    ))?;
                    if count == 0 {
                        return Ok(bytes);
                    }
                    if bytes.len() + count as usize > limit {
                        return Err(io::Error::other("Update response is too large"));
                    }
                    bytes.extend_from_slice(&buffer[..count as usize]);
                }
            }
        }
        Err(io::Error::other("Too many update redirects"))
    })();
    response.map_err(|e| e.to_string())
}

fn check(current: &str) -> Result<Option<Update>, String> {
    let release: Release = serde_json::from_slice(&fetch(API, 1024 * 1024, false)?)
        .map_err(|_| "Invalid GitHub release response.")?;
    let tag = release
        .tag_name
        .strip_prefix('v')
        .ok_or("Invalid release tag.")?;
    let latest = version(tag).ok_or("Invalid release version.")?;
    if release.draft
        || release.prerelease
        || latest <= version(current).ok_or("Invalid current version.")?
    {
        return Ok(None);
    }
    let exe = asset(&release, EXE, MAX_EXE)?;
    let checksum_asset = asset(&release, CHECKSUM, 1024)?;
    let expected = checksum(&fetch(&checksum_asset.browser_download_url, 1024, true)?)
        .ok_or("Invalid published checksum.")?;
    if let Some(digest) = &exe.digest
        && !digest.eq_ignore_ascii_case(&format!("sha256:{expected}"))
    {
        return Err("GitHub asset digest and published checksum disagree.".into());
    }
    let bytes = fetch(&exe.browser_download_url, exe.size, true)?;
    if bytes.len() != exe.size || !bytes.starts_with(b"MZ") || sha256(&bytes)? != expected {
        return Err("Downloaded executable failed verification.".into());
    }
    Ok(Some(Update {
        version: tag.into(),
        bytes,
    }))
}

fn file_id(file: &File) -> io::Result<(u32, u32, u32)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    ok(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) })?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || info.nNumberOfLinks != 1 {
        return Err(io::Error::other(
            "Executable must be a regular file without links",
        ));
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

struct Installation {
    exe: PathBuf,
    identity: (u32, u32, u32),
}
impl Installation {
    fn current() -> io::Result<Self> {
        let exe = env::current_exe()?;
        let identity = file_id(&crate::safety::plain_read(&exe)?)?;
        Ok(Self { exe, identity })
    }
    fn install(
        &self,
        bytes: &[u8],
        launch: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let exe = self.exe.canonicalize()?;
        let dir = exe
            .parent()
            .ok_or_else(|| io::Error::other("Missing executable directory"))?;
        let _guard = crate::safety::pin_dir(dir)?;
        // Serialize updates from multiple application instances.
        let _lock = OpenOptions::new()
            .write(true)
            .access_mode(GENERIC_WRITE | DELETE)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(exe.with_extension("exe.scc-update-lock"))?;
        if file_id(&crate::safety::plain_read(&exe)?)? != self.identity {
            return Err(io::Error::other(
                "Executable changed since launch. Restart before updating.",
            ));
        }
        replace(&exe, bytes, launch)
    }
}

fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    ok(unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) })
}

fn replace(
    exe: &Path,
    bytes: &[u8],
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let dir = exe
        .parent()
        .ok_or_else(|| io::Error::other("Missing executable directory"))?;
    let mut staged = tempfile::Builder::new()
        .prefix(".scc-update-")
        .suffix(".tmp")
        .tempfile_in(dir)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    let staged = staged.into_temp_path();
    let backup = exe.with_extension(format!(
        "exe.previous-{}-{}",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    ));
    // Moving a running Windows image is supported. Neither move may overwrite
    // a pre-existing file. Keep the old image as a recoverable backup.
    move_new(exe, &backup)?;
    if let Err(error) = move_new(&staged, exe) {
        return restore(&backup, exe, error);
    }
    if let Err(error) = launch(exe) {
        move_new(exe, &staged).map_err(|e| {
            io::Error::other(format!(
                "Could not restart: {error}. Previous executable: {}. Rollback failed: {e}",
                backup.display()
            ))
        })?;
        return restore(&backup, exe, error);
    }
    Ok(())
}

fn restore(backup: &Path, exe: &Path, original: io::Error) -> io::Result<()> {
    match move_new(backup, exe) {
        Ok(()) => Err(original),
        Err(e) => Err(io::Error::other(format!(
            "{original}. Restore {} manually: {e}",
            backup.display()
        ))),
    }
}

pub struct Updater {
    installation: Result<Installation, String>,
    receiver: Option<Receiver<Result<Option<Update>, String>>>,
    pending: Option<Update>,
    pub status: String,
}
impl Default for Updater {
    fn default() -> Self {
        Self {
            installation: Installation::current().map_err(|e| e.to_string()),
            receiver: None,
            pending: None,
            status: "No update check yet.".into(),
        }
    }
}
impl Updater {
    pub fn busy(&self) -> bool {
        self.receiver.is_some() || self.pending.is_some()
    }
    pub fn start(&mut self, ctx: &eframe::egui::Context) {
        if self.busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let _ = sender.send(check(env!("CARGO_PKG_VERSION")));
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.receiver = Some(receiver);
                self.status = "Checking GitHub and downloading any new release…".into();
            }
            Err(e) => self.status = format!("Could not start update check: {e}"),
        }
    }
    pub fn poll(&mut self, ctx: &eframe::egui::Context, can_restart: bool) -> bool {
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok(Ok(Some(update))) => {
                    self.status = format!(
                        "v{} verified. Restarting when idle. Save or cancel any unsaved changes.",
                        update.version
                    );
                    self.pending = Some(update);
                    self.receiver = None;
                }
                Ok(Ok(None)) => {
                    self.status = "You are up to date.".into();
                    self.receiver = None;
                }
                Ok(Err(e)) => {
                    self.status = format!("Update check failed: {e}");
                    self.receiver = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = "Update check stopped unexpectedly.".into();
                    self.receiver = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        }
        if can_restart && let Some(update) = self.pending.take() {
            let result = self
                .installation
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|i| {
                    i.install(&update.bytes, |_| Command::new(&i.exe).spawn().map(|_| ()))
                        .map_err(|e| e.to_string())
                });
            match result {
                Ok(()) => return true,
                Err(e) => self.status = format!("Could not install update: {e}"),
            }
        }
        if self.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn validates_release_input() {
        assert!(version("1.10.0") > version("1.9.0"));
        assert!(version("1.0.0-beta").is_none());
        assert!(version("01.0.0").is_none());
        assert!(url_parts("https://github.com.evil.test/file").is_none());
        assert!(url_parts("http://github.com/file").is_none());
        assert!(url_parts("https://github.com@evil.test/file").is_none());
        let hash = sha256(b"abc").unwrap();
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(checksum(format!("{hash}  {EXE}\n").as_bytes()), Some(hash));
    }
    #[test]
    fn failed_restart_restores_original() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(EXE);
        fs::write(&exe, b"original").unwrap();
        assert!(replace(&exe, b"update", |_| Err(io::Error::other("launch failed"))).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    #[test]
    fn replaces_running_image_and_launches_same_path() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("custom name.exe");
        let bytes = fs::read(env::current_exe().unwrap()).unwrap();
        fs::write(&exe, &bytes).unwrap();
        let installation = Installation {
            identity: file_id(&crate::safety::plain_read(&exe).unwrap()).unwrap(),
            exe: exe.canonicalize().unwrap(),
        };
        let mut child = Command::new(&exe)
            .args([
                "--ignored",
                "--exact",
                "updater::tests::running_image_fixture",
            ])
            .current_dir(dir.path())
            .env("SCC_UPDATE_TEST_CHILD", "1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let ready = dir.path().join("ready");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let result = if ready.exists() {
            installation.install(&bytes, |path| {
                let output = Command::new(path).arg("--list").output()?;
                if !output.status.success() {
                    return Err(io::Error::other("Updated image could not launch"));
                }
                Ok(())
            })
        } else {
            Err(io::Error::other("Test executable did not start"))
        };
        let _ = child.kill();
        child.wait().unwrap();
        result.unwrap();
        assert_eq!(fs::read(&exe).unwrap(), bytes);
        assert!(!exe.with_extension("exe.scc-update-lock").exists());
        assert_ne!(
            file_id(&crate::safety::plain_read(&exe).unwrap()).unwrap(),
            installation.identity
        );
    }
    #[test]
    #[ignore = "Child process fixture for the running-image replacement test"]
    fn running_image_fixture() {
        if env::var_os("SCC_UPDATE_TEST_CHILD").is_none() {
            return;
        }
        fs::write("ready", b"ready").unwrap();
        std::thread::sleep(Duration::from_secs(8));
    }
    #[test]
    #[ignore = "Downloads and verifies the public release without replacing any executable"]
    fn live_release_download() {
        assert!(check("0.0.0").unwrap().is_some());
    }
}
