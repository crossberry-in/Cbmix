//! Mozhi package integration ("auto create pkgs").
//!
//! Cbmix vendors its two Mozhi packages (`cbmix-agent`, `cbmix-ui`) inside
//! the binary, materializes them under `<home>/vendor-pkgs/` on boot and
//! installs them into the global Mozhi package registry (`~/.mozhi/packages`
//! via `mz install -g`) when the `mz` tool is available. After that:
//!
//! - agent scripts (`mozhi_run`, skills) can `import cbmix_agent`
//! - the server serves the UI theme from the real package:
//!   GET /api/pkg/cbmix-ui/tokens executes `cbmix_ui.tokens()` in the
//!   interpreter and returns its JSON

use std::path::PathBuf;
use std::sync::OnceLock;

pub const CBMIX_AGENT_MAIN: &str = include_str!("../../../packages/cbmix-agent/src/main.mz");
pub const CBMIX_AGENT_MANIFEST: &str = include_str!("../../../packages/cbmix-agent/mozhi.toml");
pub const CBMIX_UI_MAIN: &str = include_str!("../../../packages/cbmix-ui/src/main.mz");
pub const CBMIX_UI_MANIFEST: &str = include_str!("../../../packages/cbmix-ui/mozhi.toml");

/// Built-in fallback used when no Mozhi interpreter is installed. Keep in
/// sync with packages/cbmix-ui/src/main.mz.
pub const FALLBACK_TOKENS: &str = r##"{"light":{"accent":"#d81e2c","accent_hover":"#b3151f","accent_soft":"#fdeef0","bg":"#ffffff","bg_soft":"#fafafa","bg_panel":"#f4f4f4","text":"#121212","text_muted":"#6b6b6b","border":"#e5e5e5","danger":"#c01824","ok":"#1a7f37","warn":"#b26a00"},"dark":{"accent":"#ff3341","accent_hover":"#ff6672","accent_soft":"#2a1417","bg":"#0d0d0d","bg_soft":"#121212","bg_panel":"#1a1a1a","text":"#f6f6f6","text_muted":"#9a9a9a","border":"#2c2c2c","danger":"#ff6672","ok":"#4ade80","warn":"#ffb3b9"},"meta":{"name":"cbmix-ui","version":"1.0.0","palette":"red-white-black","source":"fallback"}}"##;

struct VendoredPkg {
    name: &'static str,
    manifest: &'static str,
    main: &'static str,
}

static VENDORED: &[VendoredPkg] = &[
    VendoredPkg { name: "cbmix-agent", manifest: CBMIX_AGENT_MANIFEST, main: CBMIX_AGENT_MAIN },
    VendoredPkg { name: "cbmix-ui", manifest: CBMIX_UI_MANIFEST, main: CBMIX_UI_MAIN },
];

/// Write the vendored packages to disk and install them globally with `mz`.
/// Safe to call on every boot; returns the staging root (may not exist if
/// nothing could be done).
pub fn ensure_packages(home: &std::path::Path) -> Option<PathBuf> {
    let root = home.join("vendor-pkgs");
    let mut installed_any = false;
    for pkg in VENDORED {
        let dir = root.join(pkg.name);
        let src = dir.join("src");
        if std::fs::create_dir_all(&src).is_err() {
            continue;
        }
        let m = dir.join("mozhi.toml");
        let s = dir.join("src/main.mz");
        // only rewrite when content differs (keeps `mz install --force` cheap)
        write_if_changed(&m, pkg.manifest);
        write_if_changed(&s, pkg.main);
        installed_any |= mz_install(&dir);
    }
    if installed_any {
        Some(root)
    } else {
        None
    }
}

fn write_if_changed(path: &std::path::Path, data: &str) {
    if std::fs::read_to_string(path).ok().as_deref() == Some(data) {
        return;
    }
    let _ = std::fs::write(path, data);
}

fn mz_install(dir: &std::path::Path) -> bool {
    let exe = match find_mz() {
        Some(p) => p,
        None => return false,
    };
    let out = std::process::Command::new(&exe)
        .args(["install", &dir.to_string_lossy(), "-g", "--force"])
        .stdin(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => o.status.success(),
        Err(_) => false,
    }
}

/// Locate the `mz` package tool: sibling of the mozhi interpreter, then
/// ~/.mozhi/bin/mz, then $PATH.
fn find_mz() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(mozhi) = cbmix_core::mozhi::locate() {
        candidates.push(mozhi.with_file_name(if cfg!(windows) { "mz.exe" } else { "mz" }));
    }
    let real_home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    candidates.push(
        PathBuf::from(real_home)
            .join(".mozhi")
            .join("bin")
            .join(if cfg!(windows) { "mz.exe" } else { "mz" }),
    );
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join(if cfg!(windows) { "mz.exe" } else { "mz" }));
        }
    }
    candidates.into_iter().find(|c| c.is_file())
}

static UI_TOKENS_CACHE: OnceLock<String> = OnceLock::new();

/// Execute `cbmix_ui.tokens()` through the Mozhi interpreter. Falls back to
/// the built-in palette when the interpreter or the package is unavailable.
pub async fn ui_tokens() -> String {
    if let Some(cached) = UI_TOKENS_CACHE.get() {
        return cached.clone();
    }
    let code = "import cbmix_ui\necho(cbmix_ui.tokens())";
    let timeout = std::time::Duration::from_secs(15);
    let result = match cbmix_core::mozhi::locate() {
        Some(_) => cbmix_core::mozhi::run_code(code, &std::env::temp_dir(), timeout).await,
        None => Err("mozhi interpreter not found".into()),
    };
    let tokens = match result {
        Ok(out) if out.exit_code == 0 && !out.stdout.trim().is_empty() => {
            let s = out.stdout.trim().to_string();
            // sanity: must parse as JSON, else fall back
            match serde_json::from_str::<serde_json::Value>(&s) {
                Ok(v) if v.get("light").is_some() && v.get("dark").is_some() => {
                    // mark provenance
                    let mut v = v;
                    if let Some(meta) = v.get_mut("meta").and_then(|m| m.as_object_mut()) {
                        meta.insert("source".into(), serde_json::json!("mozhi-cb:cbmix-ui"));
                    }
                    serde_json::to_string(&v).unwrap_or_else(|_| s)
                }
                _ => FALLBACK_TOKENS.to_string(),
            }
        }
        _ => FALLBACK_TOKENS.to_string(),
    };
    let _ = UI_TOKENS_CACHE.set(tokens.clone());
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendored_manifests_match_names() {
        for p in VENDORED {
            assert!(p.manifest.contains(&format!("name = \"{}\"", p.name)));
            assert!(p.main.contains("pub fn"));
        }
    }

    #[tokio::test]
    async fn tokens_parse_or_fallback() {
        let t = ui_tokens().await;
        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
        assert!(v.get("light").is_some());
        assert_eq!(v["meta"]["palette"], "red-white-black");
    }
}
