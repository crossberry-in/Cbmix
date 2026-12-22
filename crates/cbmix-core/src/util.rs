//! Small shared helpers: paths, ids, timestamps, atomic file writes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Root directory for all cbmix state (`~/.cbmix` unless CBMIX_HOME is set).
pub fn home_dir() -> PathBuf {
    if let Ok(p) = std::env::var("CBMIX_HOME") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".cbmix")
}

pub fn sessions_dir() -> PathBuf {
    home_dir().join("sessions")
}

pub fn attachments_dir() -> PathBuf {
    home_dir().join("attachments").join("v1")
}

pub fn credentials_path() -> PathBuf {
    home_dir().join(".credentials.json")
}

pub fn settings_path() -> PathBuf {
    home_dir().join("settings.json")
}

pub fn skills_dir() -> PathBuf {
    home_dir().join("skills")
}

pub fn launch_token_path() -> PathBuf {
    home_dir().join("launch.token")
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

static COUNTER: AtomicU64 = AtomicU64::new(1);

/// Short unique id: timestamp-hex + monotonic counter. Good enough for
/// session/event ids; no crypto needs.
pub fn new_id(prefix: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = (now_ms() as u64) & 0xffff_ffff;
    format!("{}_{:08x}{:04x}", prefix, t, n & 0xffff)
}

/// Random hex token (from the OS CSPRNG via /dev/urandom on unix, otherwise
/// a time+counter fallback that is still unpredictable enough for local use).
pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    if read_urandom(&mut buf).is_err() {
        // fallback: mix time + address entropy
        for (i, b) in buf.iter_mut().enumerate() {
            *b = ((now_ms() as usize + i * 7919) >> (i % 7)) as u8;
        }
    }
    buf.iter().map(|b| format!("{:02x}", b)).collect()
}

fn read_urandom(buf: &mut [u8]) -> std::io::Result<()> {
    let mut f = fs::File::open("/dev/urandom")?;
    f.read_exact(buf)
}

trait ReadExactExt: std::io::Read {
    fn read_exact(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
        let mut off = 0;
        while off < buf.len() {
            let n = std::io::Read::read(self, &mut buf[off..])?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "short read",
                ));
            }
            off += n;
        }
        Ok(())
    }
}
impl<T: std::io::Read> ReadExactExt for T {}

/// RFC3339-ish local timestamp: 2026-12-22T10:30:00Z (UTC).
pub fn iso_utc(ms: i64) -> String {
    let secs = ms / 1000;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since epoch -> (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Write a file atomically (tmp + rename) with mode 0600 when asked.
pub fn write_file_atomic(path: &Path, data: &[u8], private: bool) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if private { 0o600 } else { 0o644 };
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
    }
    fs::rename(&tmp, path)
}

/// Sanitize an arbitrary string into a filesystem-friendly slug.
pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_alphanumeric() {
            // keep other scripts as-is when safe
            if !matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                out.push(ch);
            } else {
                out.push('-');
            }
        } else if ch == ' ' || ch == '\t' {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "default".into()
    } else if trimmed.len() > 64 {
        trimmed[..64].to_string()
    } else {
        trimmed
    }
}

/// Ensure a path stays inside `root` (rejects traversal outside the tree).
pub fn path_within(root: &Path, candidate: &Path) -> Option<PathBuf> {
    let cand = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    };
    let root_abs = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let cand_abs = cand.canonicalize().unwrap_or_else(|_| cand.clone());
    if cand_abs.starts_with(&root_abs) {
        Some(cand_abs)
    } else {
        None
    }
}

/// Rough token estimate for UI stats when a provider does not report usage.
pub fn estimate_tokens(s: &str) -> u64 {
    (s.chars().count() as f64 / 3.6).ceil() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1797904800000), "2026-12-22T02:00:00Z");
    }

    #[test]
    fn slug() {
        assert_eq!(slugify("My Project!!"), "my-project");
        assert_eq!(slugify("///"), "default");
    }
}
