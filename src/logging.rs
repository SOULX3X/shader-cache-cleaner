use std::{fmt::Write, path::Path, time::Duration};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

pub fn clock() -> String {
    let mut t = SYSTEMTIME::default();
    // SAFETY: GetLocalTime writes one initialized SYSTEMTIME.
    unsafe { GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

pub fn size(n: u64) -> String {
    let mut v = n as f64;
    let units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let mut index = 0;
    while v >= 1024.0 && index < units.len() - 1 {
        v /= 1024.0;
        index += 1;
    }
    if index == 0 {
        format!("{n} B")
    } else {
        format!("{v:.2} {}", units[index])
    }
}

pub fn number(n: u64) -> String {
    let mut s = n.to_string();
    for i in (1..s.len()).rev().skip(2).step_by(3) {
        s.insert(i, ',');
    }
    s
}

#[derive(Default, Debug, Clone)]
pub struct Log {
    pub lines: Vec<String>,
    pub omitted: usize,
}
impl Log {
    pub fn add(&mut self, path: &Path, message: impl std::fmt::Display) {
        if self.lines.len() < 200 {
            self.lines.push(format!("{}  —  {message}", path.display()));
        } else {
            self.omitted += 1;
        }
    }
    pub fn merge(&mut self, other: &Self) {
        let n = other
            .lines
            .len()
            .min(200usize.saturating_sub(self.lines.len()));
        self.lines.extend_from_slice(&other.lines[..n]);
        self.omitted += other.omitted + other.lines.len() - n;
    }
    pub fn text(&self) -> String {
        let mut out = self.lines.join("\n");
        if self.omitted > 0 {
            let _ = write!(out, "\n{} more events omitted", self.omitted);
        }
        out
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub deleted: u64,
    pub skipped: u64,
    pub failed: u64,
    pub folders: u64,
    pub recovered: u64,
    pub logical: u64,
    pub remaining: Option<u64>,
    pub elapsed: Duration,
    pub cancelled: bool,
    pub log: Log,
}
impl Report {
    pub fn summary(&self) -> String {
        format!(
            "{}\nDeleted files    {}\nSkipped files    {}\nFailed files    {}\nSkipped folders / traversal issues    {}\nRecovered allocation    {} ({} bytes)\nDeleted file lengths    {} bytes\nRemaining cache    {}\nElapsed    {:.2} s",
            if self.cancelled {
                "Cleanup cancelled"
            } else {
                "Cleanup results"
            },
            self.deleted,
            self.skipped,
            self.failed,
            self.folders,
            size(self.recovered),
            self.recovered,
            self.logical,
            self.remaining
                .map(size)
                .unwrap_or_else(|| "Incomplete scan".into()),
            self.elapsed.as_secs_f32()
        )
    }
}
