//! Mozhi scripting bridge. Cbmix ships Mozhi skills and lets the agent (and
//! power users) run `.mz` scripts through the Mozhi interpreter, which is
//! looked up in this order: $MOZHI_BIN, $PATH, ~/.mozhi/bin/mozhi.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

pub struct MozhiOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// Locate the interpreter without executing it.
pub fn locate() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MOZHI_BIN") {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(if cfg!(windows) { "mozhi.exe" } else { "mozhi" });
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    // standard install location: ~/.mozhi/bin/mozhi (real user home)
    let real_home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    let cand = PathBuf::from(real_home).join(".mozhi").join("bin").join("mozhi");
    if cand.is_file() {
        return Some(cand);
    }
    None
}

pub fn is_available() -> bool {
    locate().is_some()
}

async fn run(binary: &PathBuf, args: &[&str], stdin_code: Option<&str>, cwd: Option<&std::path::Path>, timeout: Duration) -> Result<MozhiOutput, String> {
    let child = tokio::process::Command::new(binary)
        .args(args)
        .current_dir(cwd.unwrap_or(&std::env::temp_dir()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if stdin_code.is_some() { Stdio::piped() } else { Stdio::null() })
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("spawn mozhi: {}", e))?;

    let out = tokio::time::timeout(timeout, async move {
        let mut child = child;
        if let Some(code) = stdin_code {
            if let Some(mut sin) = child.stdin.take() {
                let _ = sin.write_all(code.as_bytes()).await;
                let _ = sin.shutdown().await;
            }
        }
        child.wait_with_output().await
    })
    .await;

    match out {
        Err(_) => Err(format!("mozhi timed out after {}s", timeout.as_secs())),
        Ok(Err(e)) => Err(format!("mozhi wait: {}", e)),
        Ok(Ok(output)) => Ok(MozhiOutput {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            exit_code: output.status.code().unwrap_or(-1),
        }),
    }
}

/// Run a `.mz` file: `mozhi run <file>`.
pub async fn run_file(path: &std::path::Path, timeout: Duration) -> Result<MozhiOutput, String> {
    let binary = locate().ok_or_else(|| "mozhi not found".to_string())?;
    run(&binary, &["run", &path.to_string_lossy()], None, None, timeout).await
}

/// Run inline code by writing a temp .mz file (keeps `run` semantics).
pub async fn run_code(code: &str, cwd: &std::path::Path, timeout: Duration) -> Result<MozhiOutput, String> {
    let binary = locate().ok_or_else(|| "mozhi not found".to_string())?;
    let tmp = std::env::temp_dir().join(format!("cbmix-{}.mz", crate::util::new_id("mz")));
    std::fs::write(&tmp, code).map_err(|e| format!("write temp script: {}", e))?;
    let res = run(&binary, &["run", &tmp.to_string_lossy()], None, Some(cwd), timeout).await;
    let _ = std::fs::remove_file(&tmp);
    res
}

/// Probe the interpreter version (`mozhi --help` first line, cheap).
pub async fn version() -> Option<String> {
    let binary = locate()?;
    match run(&binary, &["--help"], None, None, Duration::from_secs(10)).await {
        Ok(out) => out
            .stdout
            .lines()
            .next()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty()),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn runs_scripts_when_present() {
        if !is_available() {
            eprintln!("mozhi not installed; skipping");
            return;
        }
        let out = run_code("echo(\"hi from test\")", &std::env::temp_dir(), Duration::from_secs(20)).await.unwrap();
        assert_eq!(out.exit_code, 0);
        assert!(out.stdout.contains("hi from test"));
    }
}
