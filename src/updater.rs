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
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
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
#[derive(Clone, Deserialize)]
struct Asset {
    name: String,
    size: usize,
    browser_download_url: String,
    digest: Option<String>,
}
struct Offer {
    version: String,
    exe: Asset,
    checksum: Asset,
}
struct Update {
    version: String,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct DownloadProgress {
    received: AtomicUsize,
    cancelled: AtomicBool,
}
impl DownloadProgress {
    fn record(&self, received: usize) -> io::Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Download cancelled",
            ));
        }
        self.received.store(received, Ordering::Relaxed);
        Ok(())
    }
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

fn fetch(
    url: &str,
    limit: usize,
    redirects: bool,
    mut progress: impl FnMut(usize) -> io::Result<()>,
) -> Result<Vec<u8>, String> {
    let response = (|| -> io::Result<Vec<u8>> {
        progress(0)?;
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
            progress(0)?;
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
                    progress(bytes.len())?;
                }
            }
        }
        Err(io::Error::other("Too many update redirects"))
    })();
    response.map_err(|e| e.to_string())
}

fn check(current: &str) -> Result<Option<Offer>, String> {
    let release: Release = serde_json::from_slice(&fetch(API, 1024 * 1024, false, |_| Ok(()))?)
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
    Ok(Some(Offer {
        version: tag.into(),
        exe: asset(&release, EXE, MAX_EXE)?.clone(),
        checksum: asset(&release, CHECKSUM, 1024)?.clone(),
    }))
}

fn download(offer: Offer, progress: &DownloadProgress) -> Result<Update, String> {
    let exe = &offer.exe;
    let expected = checksum(&fetch(
        &offer.checksum.browser_download_url,
        1024,
        true,
        |_| progress.record(0),
    )?)
    .ok_or("Invalid published checksum.")?;
    if let Some(digest) = &exe.digest
        && !digest.eq_ignore_ascii_case(&format!("sha256:{expected}"))
    {
        return Err("GitHub asset digest and published checksum disagree.".into());
    }
    let bytes = fetch(&exe.browser_download_url, exe.size, true, |received| {
        progress.record(received)
    })?;
    if bytes.len() != exe.size || !bytes.starts_with(b"MZ") || sha256(&bytes)? != expected {
        return Err("Downloaded executable failed verification.".into());
    }
    progress.record(bytes.len()).map_err(|e| e.to_string())?;
    Ok(Update {
        version: offer.version,
        bytes,
    })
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum RestartChoice {
    Ask,
    Later,
    Now,
}

enum State {
    Idle(String),
    Checking {
        receiver: Receiver<Result<Option<Offer>, String>>,
        automatic: bool,
    },
    Available(Offer),
    Downloading {
        receiver: Receiver<Result<Update, String>>,
        progress: Arc<DownloadProgress>,
        version: String,
        total: usize,
    },
    Ready {
        update: Update,
        choice: RestartChoice,
    },
    Current,
    Failed(String),
}

pub enum Popup {
    Checking,
    Available {
        version: String,
        size: usize,
    },
    Downloading {
        version: String,
        received: usize,
        total: usize,
    },
    Ready {
        version: String,
    },
    Waiting {
        version: String,
    },
    Current,
    Failed(String),
}

pub struct Updater {
    installation: Result<Installation, String>,
    state: State,
    show_popup: bool,
}
impl Default for Updater {
    fn default() -> Self {
        Self {
            installation: Installation::current().map_err(|e| e.to_string()),
            state: State::Idle("No update check yet.".into()),
            show_popup: false,
        }
    }
}
impl Updater {
    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            State::Checking { .. }
                | State::Available(_)
                | State::Downloading { .. }
                | State::Ready {
                    choice: RestartChoice::Ask | RestartChoice::Now,
                    ..
                }
        )
    }

    pub fn button_label(&self) -> &'static str {
        if matches!(self.state, State::Ready { .. }) {
            "Restart to update"
        } else {
            "Check for updates"
        }
    }

    pub fn status(&self) -> String {
        match &self.state {
            State::Idle(text) | State::Failed(text) => text.clone(),
            State::Checking { .. } => "Checking GitHub for updates…".into(),
            State::Available(offer) => format!("v{} is available.", offer.version),
            State::Downloading { version, .. } => format!("Downloading v{version}…"),
            State::Ready { update, choice } => match choice {
                RestartChoice::Ask => {
                    format!("v{} is verified and ready to install.", update.version)
                }
                RestartChoice::Later => format!(
                    "v{} will install when the application closes. Restart to use it sooner.",
                    update.version
                ),
                RestartChoice::Now => format!(
                    "v{} is ready. Restarting when idle. Save or cancel any unsaved changes.",
                    update.version
                ),
            },
            State::Current => "You are up to date.".into(),
        }
    }

    pub fn popup(&self) -> Option<Popup> {
        if !self.show_popup {
            return None;
        }
        match &self.state {
            State::Checking { .. } => Some(Popup::Checking),
            State::Available(offer) => Some(Popup::Available {
                version: offer.version.clone(),
                size: offer.exe.size,
            }),
            State::Downloading {
                version,
                progress,
                total,
                ..
            } => Some(Popup::Downloading {
                version: version.clone(),
                received: progress.received.load(Ordering::Relaxed),
                total: *total,
            }),
            State::Ready {
                update,
                choice: RestartChoice::Now,
            } => Some(Popup::Waiting {
                version: update.version.clone(),
            }),
            State::Ready { update, .. } => Some(Popup::Ready {
                version: update.version.clone(),
            }),
            State::Current => Some(Popup::Current),
            State::Failed(error) => Some(Popup::Failed(error.clone())),
            State::Idle(_) => None,
        }
    }

    pub fn start(&mut self, ctx: &eframe::egui::Context, automatic: bool) {
        if self.busy() {
            return;
        }
        self.show_popup = true;
        if matches!(self.state, State::Ready { .. }) {
            // A deferred download can be used again without another network request.
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.state = match std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let _ = sender.send(check(env!("CARGO_PKG_VERSION")));
                ctx.request_repaint();
            }) {
            Ok(_) => State::Checking {
                receiver,
                automatic,
            },
            Err(e) => State::Failed(format!("Could not start update check: {e}")),
        };
    }

    pub fn approve(&mut self, ctx: &eframe::egui::Context) {
        if !matches!(self.state, State::Available(_)) {
            return;
        }
        let State::Available(offer) =
            std::mem::replace(&mut self.state, State::Idle(String::new()))
        else {
            unreachable!()
        };
        let version = offer.version.clone();
        let total = offer.exe.size;
        let progress = Arc::new(DownloadProgress::default());
        let worker_progress = progress.clone();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.state = match std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let _ = sender.send(download(offer, &worker_progress));
                ctx.request_repaint();
            }) {
            Ok(_) => State::Downloading {
                receiver,
                progress,
                version,
                total,
            },
            Err(e) => State::Failed(format!("Could not start update download: {e}")),
        };
    }

    pub fn dismiss(&mut self) {
        self.show_popup = false;
        match &mut self.state {
            State::Checking { .. } => self.state = State::Idle("Update check cancelled.".into()),
            State::Available(_) => self.state = State::Idle("Update skipped.".into()),
            State::Downloading { progress, .. } => {
                progress.cancelled.store(true, Ordering::Relaxed);
                self.state = State::Idle("Update download cancelled.".into());
            }
            State::Ready { choice, .. } => *choice = RestartChoice::Later,
            _ => {}
        }
    }

    pub fn restart_now(&mut self, show_waiting: bool) {
        if let State::Ready { choice, .. } = &mut self.state {
            *choice = RestartChoice::Now;
            self.show_popup = show_waiting;
        }
    }

    pub fn pending_on_exit(&self) -> bool {
        matches!(
            self.state,
            State::Ready {
                choice: RestartChoice::Later | RestartChoice::Now,
                ..
            }
        )
    }

    fn apply(&mut self, restart: bool) -> Result<(), String> {
        let State::Ready { update, .. } =
            std::mem::replace(&mut self.state, State::Idle(String::new()))
        else {
            return Err("No downloaded update.".into());
        };
        self.show_popup = false;
        self.installation
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|installation| {
                installation
                    .install(&update.bytes, |_| {
                        if restart {
                            Command::new(&installation.exe).spawn()?;
                        }
                        Ok(())
                    })
                    .map_err(|e| e.to_string())
            })
    }

    pub fn install_on_exit(&mut self) -> Result<(), String> {
        if self.pending_on_exit() {
            self.apply(false)
        } else {
            Ok(())
        }
    }

    pub fn poll(&mut self, ctx: &eframe::egui::Context, can_restart: bool) -> bool {
        let next = match &self.state {
            State::Checking {
                receiver,
                automatic,
            } => match receiver.try_recv() {
                Ok(Ok(Some(offer))) => Some(State::Available(offer)),
                Ok(Ok(None)) => {
                    self.show_popup = !automatic;
                    Some(State::Current)
                }
                Ok(Err(e)) => Some(State::Failed(format!("Update check failed: {e}"))),
                Err(TryRecvError::Disconnected) => {
                    Some(State::Failed("Update check stopped unexpectedly.".into()))
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    None
                }
            },
            State::Downloading { receiver, .. } => match receiver.try_recv() {
                Ok(Ok(update)) => Some(State::Ready {
                    update,
                    choice: RestartChoice::Ask,
                }),
                Ok(Err(e)) => Some(State::Failed(format!("Update download failed: {e}"))),
                Err(TryRecvError::Disconnected) => Some(State::Failed(
                    "Update download stopped unexpectedly.".into(),
                )),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    None
                }
            },
            _ => None,
        };
        if let Some(next) = next {
            self.state = next;
        }
        if matches!(
            self.state,
            State::Ready {
                choice: RestartChoice::Now,
                ..
            }
        ) {
            if can_restart {
                match self.apply(true) {
                    Ok(()) => return true,
                    Err(e) => {
                        self.state = State::Failed(format!("Could not install update: {e}"));
                        self.show_popup = true;
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn test_updater(state: State) -> Updater {
        Updater {
            installation: Err("Test installation unavailable".into()),
            state,
            show_popup: true,
        }
    }

    #[test]
    fn check_only_offers_update_and_never_downloads_without_approval() {
        let (sender, receiver) = mpsc::channel();
        let offer = Offer {
            version: "9.0.0".into(),
            exe: Asset {
                name: EXE.into(),
                size: 100,
                browser_download_url: String::new(),
                digest: None,
            },
            checksum: Asset {
                name: CHECKSUM.into(),
                size: 92,
                browser_download_url: String::new(),
                digest: None,
            },
        };
        let mut updater = test_updater(State::Checking {
            receiver,
            automatic: true,
        });
        let ctx = eframe::egui::Context::default();
        assert!(matches!(updater.popup(), Some(Popup::Checking)));
        sender.send(Ok(Some(offer))).unwrap();
        assert!(!updater.poll(&ctx, true));
        assert!(matches!(
            updater.popup(),
            Some(Popup::Available { size: 100, .. })
        ));
        assert!(!updater.poll(&ctx, true));
        assert!(matches!(updater.state, State::Available(_)));
        updater.dismiss();
        assert!(updater.popup().is_none());
        assert!(!updater.busy());
    }

    #[test]
    fn startup_dismisses_up_to_date_but_manual_check_reports_it() {
        for automatic in [true, false] {
            let (sender, receiver) = mpsc::channel();
            let mut updater = test_updater(State::Checking {
                receiver,
                automatic,
            });
            sender.send(Ok(None)).unwrap();
            assert!(!updater.poll(&eframe::egui::Context::default(), true));
            assert_eq!(updater.popup().is_none(), automatic);
            assert_eq!(updater.status(), "You are up to date.");
        }
    }

    #[test]
    fn download_progress_is_measured_and_restart_later_waits_until_exit() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(EXE);
        fs::write(&exe, b"original").unwrap();
        let (sender, receiver) = mpsc::channel();
        let progress = Arc::new(DownloadProgress::default());
        let mut updater = test_updater(State::Downloading {
            receiver,
            progress: progress.clone(),
            version: "9.0.0".into(),
            total: 100,
        });
        updater.installation = Ok(Installation {
            identity: file_id(&crate::safety::plain_read(&exe).unwrap()).unwrap(),
            exe: exe.clone(),
        });
        progress.record(37).unwrap();
        assert!(matches!(
            updater.popup(),
            Some(Popup::Downloading {
                received: 37,
                total: 100,
                ..
            })
        ));
        sender
            .send(Ok(Update {
                version: "9.0.0".into(),
                bytes: b"verified update".to_vec(),
            }))
            .unwrap();
        let ctx = eframe::egui::Context::default();
        assert!(!updater.poll(&ctx, true));
        assert!(matches!(updater.popup(), Some(Popup::Ready { .. })));
        assert!(!updater.pending_on_exit());
        assert_eq!(fs::read(&exe).unwrap(), b"original");
        updater.dismiss();
        assert!(updater.pending_on_exit());
        assert!(!updater.poll(&ctx, true));
        assert_eq!(fs::read(&exe).unwrap(), b"original");
        updater.start(&ctx, false);
        assert!(matches!(updater.popup(), Some(Popup::Ready { .. })));
        updater.dismiss();
        updater.install_on_exit().unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"verified update");
    }

    #[test]
    fn cancel_download_signals_the_worker() {
        let (_sender, receiver) = mpsc::channel();
        let progress = Arc::new(DownloadProgress::default());
        let mut updater = test_updater(State::Downloading {
            receiver,
            progress: progress.clone(),
            version: "9.0.0".into(),
            total: 100,
        });
        updater.dismiss();
        assert!(progress.record(10).is_err());
        assert!(updater.popup().is_none());
        assert!(!updater.pending_on_exit());
    }

    #[test]
    fn restart_now_waits_for_idle_and_reports_install_failure() {
        let mut updater = test_updater(State::Ready {
            update: Update {
                version: "9.0.0".into(),
                bytes: vec![1, 2],
            },
            choice: RestartChoice::Ask,
        });
        let ctx = eframe::egui::Context::default();
        updater.restart_now(true);
        assert!(!updater.poll(&ctx, false));
        assert!(matches!(updater.popup(), Some(Popup::Waiting { .. })));
        assert!(!updater.poll(&ctx, true));
        assert!(matches!(updater.popup(), Some(Popup::Failed(_))));
    }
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
        let offer = check("0.0.0").unwrap().unwrap();
        assert!(download(offer, &DownloadProgress::default()).is_ok());
    }
}
