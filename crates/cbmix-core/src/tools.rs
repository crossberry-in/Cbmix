//! The agent tool set: definitions, JSON schemas and execution.
//!
//! Tool surface mirrors the upstream harness's core set — shell, file
//! read/write/edit/patch, search, web fetch/search, todos, plan mode,
//! skills, Mozhi scripting, subagents, user questions and deliverables.

use crate::mozhi;
use crate::providers::Part;
use crate::session::{Attachment, TodoItem};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

pub const TOOL_NAMES: &[&str] = &[
    "bash", "pwsh", "read", "read_image", "write", "edit", "apply_patch",
    "glob", "grep", "web_fetch", "web_search", "todo_write", "plan",
    "exit_plan_mode", "ask_user_question", "skill", "mozhi_run", "subagent",
    "present", "list_sessions",
];

pub struct ToolDefEx {
    pub name: &'static str,
    pub description: String,
    pub parameters: Value,
    /// Whether the tool may mutate anything (drives approval gating).
    pub mutating: bool,
}

pub fn tool_defs(_plan_mode: bool, mozhi_enabled: bool, web_enabled: bool) -> Vec<ToolDefEx> {
    let mut defs: Vec<ToolDefEx> = Vec::new();

    defs.push(ToolDefEx {
        name: if cfg!(windows) { "pwsh" } else { "bash" },
        description: "Run a shell command in the session workspace and return combined output. Use for builds, git, package managers, and quick checks. Long-running servers will block; prefer adding `&` with nohup for daemons.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "The shell command to run."},
                "timeout_secs": {"type": "integer", "description": "Optional timeout in seconds (default 120, max 600)."}
            },
            "required": ["command"]
        }),
        mutating: true,
    });

    defs.push(ToolDefEx {
        name: "read",
        description: "Read a UTF-8 text file with line numbers. Windowed: pass offset/limit for big files (default first 800 lines).".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "offset": {"type": "integer", "description": "1-based start line"},
                "limit": {"type": "integer", "description": "number of lines to read"}
            },
            "required": ["path"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "read_image",
        description: "Read an image file so it can be analyzed visually (requires a vision-capable model).".into(),
        parameters: json!({
            "type": "object",
            "properties": {"path": {"type": "string"}},
            "required": ["path"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "write",
        description: "Create or overwrite a file with the given content.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "content": {"type": "string"}
            },
            "required": ["path", "content"]
        }),
        mutating: true,
    });

    defs.push(ToolDefEx {
        name: "edit",
        description: "Replace an exact string in a file. old_string must appear exactly once unless replace_all is true.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "old_string": {"type": "string"},
                "new_string": {"type": "string"},
                "replace_all": {"type": "boolean", "description": "replace every occurrence (default false)"}
            },
            "required": ["path", "old_string", "new_string"]
        }),
        mutating: true,
    });

    defs.push(ToolDefEx {
        name: "apply_patch",
        description: "Apply structured file operations in one call. Ops: add (content), update (old_string/new_string), delete.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "ops": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "op": {"type": "string", "enum": ["add", "update", "delete"]},
                            "path": {"type": "string"},
                            "content": {"type": "string", "description": "for add"},
                            "old_string": {"type": "string", "description": "for update"},
                            "new_string": {"type": "string", "description": "for update"}
                        },
                        "required": ["op", "path"]
                    }
                }
            },
            "required": ["ops"]
        }),
        mutating: true,
    });

    defs.push(ToolDefEx {
        name: "glob",
        description: "Find files by wildcard pattern (**, *, ?) under the workspace.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "examples": ["src/**/*.rs"]},
                "path": {"type": "string", "description": "optional subdirectory"}
            },
            "required": ["pattern"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "grep",
        description: "Search file contents for a literal string (case-insensitive by default). Returns file:line matches.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string"},
                "path": {"type": "string"},
                "include": {"type": "string", "description": "glob filter e.g. *.rs"},
                "case_sensitive": {"type": "boolean"}
            },
            "required": ["pattern"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "web_fetch",
        description: "Fetch a URL and return readable text (HTML tags stripped). Use for docs, APIs and pages.".into(),
        parameters: json!({
            "type": "object",
            "properties": {"url": {"type": "string"}},
            "required": ["url"]
        }),
        mutating: false,
    });

    if web_enabled {
        defs.push(ToolDefEx {
            name: "web_search",
            description: "Search the web and return the top results (title, URL, snippet).".into(),
            parameters: json!({
                "type": "object",
                "properties": {"query": {"type": "string"}},
                "required": ["query"]
            }),
            mutating: false,
        });
    }

    defs.push(ToolDefEx {
        name: "todo_write",
        description: "Maintain the session todo list. Rewrite the full list each time. Status: pending | in_progress | completed | cancelled. Keep exactly one item in_progress while working.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": {"type": "string"},
                            "status": {"type": "string", "enum": ["pending", "in_progress", "completed", "cancelled"]},
                            "priority": {"type": "string", "enum": ["high", "medium", "low"]}
                        },
                        "required": ["content", "status"]
                    }
                }
            },
            "required": ["items"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "plan",
        description: "Submit an implementation plan for user approval (plan mode). The plan should list steps, files to touch, and risks.".into(),
        parameters: json!({
            "type": "object",
            "properties": {"plan": {"type": "string"}},
            "required": ["plan"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "ask_user_question",
        description: "Ask the user a clarifying question with optional choice options. Waits for their answer.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "question": {"type": "string"},
                "options": {"type": "array", "items": {"type": "string"}}
            },
            "required": ["question"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "skill",
        description: "Load a named skill's instructions into context (skills live in ~/.cbmix/skills and the bundled library).".into(),
        parameters: json!({
            "type": "object",
            "properties": {"name": {"type": "string"}},
            "required": ["name"]
        }),
        mutating: false,
    });

    if mozhi_enabled {
        defs.push(ToolDefEx {
            name: "mozhi_run",
            description: "Execute a Mozhi (.mz) script. Pass `code` to run inline, or `file` for a script on disk. Mozhi is Cbmix's built-in scripting language for automation and skill logic.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "code": {"type": "string", "description": "Mozhi source to run"},
                    "file": {"type": "string", "description": "path to a .mz file"}
                }
            }),
            mutating: true,
        });
    }

    defs.push(ToolDefEx {
        name: "subagent",
        description: "Delegate a self-contained task to a subagent that runs its own session and tool loop, then returns its final answer.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "task": {"type": "string", "description": "Complete instructions for the subagent"},
                "label": {"type": "string", "description": "short label for the subagent"}
            },
            "required": ["task"]
        }),
        mutating: true,
    });

    defs.push(ToolDefEx {
        name: "present",
        description: "Declare files produced this turn as deliverables so the user sees a changed-files summary card.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "files": {"type": "array", "items": {"type": "string"}},
                "note": {"type": "string"}
            },
            "required": ["files"]
        }),
        mutating: false,
    });

    defs.push(ToolDefEx {
        name: "list_sessions",
        description: "List recent sessions (id, title, updated time) to find earlier conversations.".into(),
        parameters: json!({"type": "object", "properties": {}}),
        mutating: false,
    });

    defs
}

/* ------------------------------ execution -------------------------------- */

pub struct ToolOutcome {
    pub ok: bool,
    /// text returned to the model
    pub output: String,
    /// extra visual parts for the user (e.g. image)
    pub images: Vec<String>,
    pub todos: Option<Vec<TodoItem>>,
    pub plan: Option<String>,
    pub question: Option<(String, Vec<String>)>,
    pub deliverables: Option<(Vec<String>, String)>,
    pub session_list: Option<Vec<String>>,
}

pub struct ToolCtx<'a> {
    pub workspace: PathBuf,
    pub client: &'a reqwest::Client,
    pub web_search_enabled: bool,
}

pub async fn execute(name: &str, args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    match name {
        "bash" | "pwsh" => exec_shell(args, ctx).await,
        "read" => exec_read(args, ctx),
        "read_image" => exec_read_image(args, ctx),
        "write" => exec_write(args, ctx),
        "edit" => exec_edit(args, ctx),
        "apply_patch" => exec_apply_patch(args, ctx),
        "glob" => exec_glob(args, ctx),
        "grep" => exec_grep(args, ctx),
        "web_fetch" => exec_web_fetch(args, ctx).await,
        "web_search" => exec_web_search(args, ctx).await,
        "todo_write" => exec_todo_write(args),
        "plan" | "exit_plan_mode" => exec_plan(args),
        "ask_user_question" => exec_ask_user(args),
        "skill" => exec_skill(args),
        "mozhi_run" => exec_mozhi(args, ctx).await,
        "present" => exec_present(args),
        "list_sessions" => ToolOutcome {
            ok: true,
            output: "__SESSION_LIST__".into(),
            images: vec![],
            todos: None,
            plan: None,
            question: None,
            deliverables: None,
            session_list: Some(vec![]), // filled by agent
        },
        _ => ToolOutcome {
            ok: false,
            output: format!("Unknown tool: {}", name),
            images: vec![],
            todos: None,
            plan: None,
            question: None,
            deliverables: None,
            session_list: None,
        },
    }
}

fn rel(workspace: &Path, p: &str) -> Result<PathBuf, String> {
    if p.trim().is_empty() {
        return Err("path is required".into());
    }
    let cand = Path::new(p);
    let joined = if cand.is_absolute() {
        cand.to_path_buf()
    } else {
        workspace.join(cand)
    };
    Ok(joined)
}

async fn exec_shell(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let command = args.get("command").and_then(|c| c.as_str()).unwrap_or("");
    if command.trim().is_empty() {
        return plain(false, "command is required");
    }
    let timeout = args
        .get("timeout_secs")
        .and_then(|t| t.as_u64())
        .unwrap_or(120)
        .clamp(1, 600);
    let start = Instant::now();
    let program = if cfg!(windows) { "powershell" } else { "sh" };
    let flag = if cfg!(windows) { "-Command" } else { "-c" };
    let mut cmd = tokio::process::Command::new(program);
    cmd.arg(flag)
        .arg(command)
        .current_dir(&ctx.workspace)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let child = cmd.spawn();
    match child {
        Err(e) => plain(false, &format!("failed to spawn shell: {}", e)),
        Ok(child) => {
            let out = tokio::time::timeout(Duration::from_secs(timeout), child.wait_with_output()).await;
            match out {
                Err(_) => plain(false, &format!("command timed out after {}s (partial output discarded)", timeout)),
                Ok(Err(e)) => plain(false, &format!("wait failed: {}", e)),
                Ok(Ok(output)) => {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let code = output.status.code().unwrap_or(-1);
                    let dur = start.elapsed().as_millis();
                    let mut text = String::new();
                    if !stdout.trim().is_empty() {
                        text.push_str(&clip_chars(&stdout, 30_000));
                    }
                    if !stderr.trim().is_empty() {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str("[stderr]\n");
                        text.push_str(&clip_chars(&stderr, 10_000));
                    }
                    if text.trim().is_empty() {
                        text = format!("(no output) exit={}", code);
                    } else {
                        text.push_str(&format!("\n[exit={}]", code));
                    }
                    text.push_str(&format!(" [{}ms]", dur));
                    plain(code == 0, &text)
                }
            }
        }
    }
}

fn exec_read(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let path = match args.get("path").and_then(|p| p.as_str()) {
        Some(p) => p,
        None => return plain(false, "path is required"),
    };
    let full = match rel(&ctx.workspace, path) {
        Ok(f) => f,
        Err(e) => return plain(false, &e),
    };
    match std::fs::read(&full) {
        Err(e) => plain(false, &format!("cannot read {}: {}", path, e)),
        Ok(bytes) => {
            if bytes.len() > 2_000_000 {
                return plain(false, &format!("{} is {} bytes; too large for one read", path, bytes.len()));
            }
            if is_probably_binary(&bytes) {
                return plain(false, &format!("{} looks binary; use read_image for pictures", path));
            }
            let text = String::from_utf8_lossy(&bytes);
            let offset = args.get("offset").and_then(|o| o.as_u64()).unwrap_or(1).max(1) as usize;
            let limit = args.get("limit").and_then(|l| l.as_u64()).unwrap_or(800).min(2000) as usize;
            let mut out = String::new();
            let mut total = 0usize;
            let mut line_no = 0usize;
            let mut emitted = 0usize;
            for line in text.lines() {
                line_no += 1;
                if line_no < offset {
                    continue;
                }
                if emitted >= limit {
                    break;
                }
                let clipped = clip_chars(line, 2000);
                out.push_str(&format!("{:>6}\t{}\n", line_no, clipped));
                emitted += 1;
                total += clipped.len();
                if total > 100_000 {
                    out.push_str("…(output truncated)\n");
                    break;
                }
            }
            if out.is_empty() {
                out = "(empty or offset beyond end of file)".into();
            }
            plain(true, &out)
        }
    }
}

fn exec_read_image(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let path = match args.get("path").and_then(|p| p.as_str()) {
        Some(p) => p,
        None => return plain(false, "path is required"),
    };
    let full = match rel(&ctx.workspace, path) {
        Ok(f) => f,
        Err(e) => return plain(false, &e),
    };
    match std::fs::read(&full) {
        Err(e) => plain(false, &format!("cannot read {}: {}", path, e)),
        Ok(bytes) => {
            if bytes.len() > 5_000_000 {
                return plain(false, "image too large (>5MB)");
            }
            let mime = match sniff_image(&bytes) {
                Some(m) => m,
                None => return plain(false, "unsupported image format (png/jpeg/gif/webp only)"),
            };
            let b64 = base64_encode(&bytes);
            ToolOutcome {
                ok: true,
                output: format!("[image: {}]", path),
                images: vec![format!("data:{};base64,{}", mime, b64)],
                todos: None,
                plan: None,
                question: None,
                deliverables: None,
                session_list: None,
            }
        }
    }
}

fn exec_write(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let path = args.get("path").and_then(|p| p.as_str()).unwrap_or("");
    let content = args.get("content").and_then(|c| c.as_str()).unwrap_or("");
    if path.is_empty() {
        return plain(false, "path is required");
    }
    let full = match rel(&ctx.workspace, path) {
        Ok(f) => f,
        Err(e) => return plain(false, &e),
    };
    if let Some(parent) = full.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return plain(false, &format!("cannot create dirs: {}", e));
        }
    }
    match std::fs::write(&full, content) {
        Err(e) => plain(false, &format!("write failed: {}", e)),
        Ok(_) => {
            let lines = content.lines().count();
            plain(true, &format!("written: {} ({} lines, {} bytes)", path, lines, content.len()))
        }
    }
}

fn exec_edit(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let path = args.get("path").and_then(|p| p.as_str()).unwrap_or("");
    let old = args.get("old_string").and_then(|c| c.as_str()).unwrap_or("");
    let new = args.get("new_string").and_then(|c| c.as_str()).unwrap_or("");
    let replace_all = args.get("replace_all").and_then(|b| b.as_bool()).unwrap_or(false);
    if path.is_empty() || old.is_empty() {
        return plain(false, "path and old_string are required");
    }
    let full = match rel(&ctx.workspace, path) {
        Ok(f) => f,
        Err(e) => return plain(false, &e),
    };
    let content = match std::fs::read_to_string(&full) {
        Err(e) => return plain(false, &format!("cannot read {}: {}", path, e)),
        Ok(c) => c,
    };
    let hits = content.matches(old).count();
    if hits == 0 {
        return plain(false, "old_string not found in file");
    }
    if hits > 1 && !replace_all {
        return plain(false, &format!("old_string matches {} times; pass replace_all=true or add more context", hits));
    }
    let updated = if replace_all { content.replace(old, new) } else { content.replacen(old, new, 1) };
    match std::fs::write(&full, &updated) {
        Err(e) => plain(false, &format!("write failed: {}", e)),
        Ok(_) => plain(true, &format!("edited: {} ({} replacement{})", path, if replace_all { hits } else { 1 }, if replace_all { "s" } else { "" })),
    }
}

fn exec_apply_patch(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let ops = match args.get("ops").and_then(|o| o.as_array()) {
        Some(o) => o.clone(),
        None => return plain(false, "ops array is required"),
    };
    let mut log = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        let kind = op.get("op").and_then(|k| k.as_str()).unwrap_or("");
        let path = op.get("path").and_then(|p| p.as_str()).unwrap_or("");
        let full = match rel(&ctx.workspace, path) {
            Ok(f) => f,
            Err(e) => return plain(false, &format!("op {}: {}", i, e)),
        };
        match kind {
            "add" => {
                let content = op.get("content").and_then(|c| c.as_str()).unwrap_or("");
                if let Some(p) = full.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                match std::fs::write(&full, content) {
                    Err(e) => return plain(false, &format!("op {} add {}: {}", i, path, e)),
                    Ok(_) => log.push(format!("+ {}", path)),
                }
            }
            "update" => {
                let old = op.get("old_string").and_then(|c| c.as_str()).unwrap_or("");
                let new = op.get("new_string").and_then(|c| c.as_str()).unwrap_or("");
                let content = match std::fs::read_to_string(&full) {
                    Err(e) => return plain(false, &format!("op {} update {}: {}", i, path, e)),
                    Ok(c) => c,
                };
                if !content.contains(old) {
                    return plain(false, &format!("op {}: old_string not found in {}", i, path));
                }
                match std::fs::write(&full, content.replacen(old, new, 1)) {
                    Err(e) => return plain(false, &format!("op {}: {}", i, e)),
                    Ok(_) => log.push(format!("~ {}", path)),
                }
            }
            "delete" => match std::fs::remove_file(&full) {
                Err(e) => return plain(false, &format!("op {} delete {}: {}", i, path, e)),
                Ok(_) => log.push(format!("- {}", path)),
            },
            other => return plain(false, &format!("op {}: unknown kind {:?}", i, other)),
        }
    }
    plain(true, &format!("patched:\n{}", log.join("\n")))
}

fn exec_glob(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let pattern = args.get("pattern").and_then(|p| p.as_str()).unwrap_or("");
    if pattern.is_empty() {
        return plain(false, "pattern is required");
    }
    let base = match args.get("path").and_then(|p| p.as_str()) {
        Some(p) => match rel(&ctx.workspace, p) {
            Ok(b) => b,
            Err(e) => return plain(false, &e),
        },
        None => ctx.workspace.clone(),
    };
    let mut results = Vec::new();
    walk(&base, &mut |p| {
        if let Some(relp) = p.strip_prefix(&base).ok().map(|r| r.to_string_lossy().to_string()) {
            if glob_match(pattern, &relp.replace('\\', "/")) {
                results.push(relp.replace('\\', "/"));
            }
        }
    });
    results.sort();
    if results.len() > 500 {
        results.truncate(500);
        results.push(format!("… (500+ shown)"));
    }
    if results.is_empty() {
        plain(true, "(no matches)")
    } else {
        plain(true, &results.join("\n"))
    }
}

fn exec_grep(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let pattern = args.get("pattern").and_then(|p| p.as_str()).unwrap_or("");
    if pattern.is_empty() {
        return plain(false, "pattern is required");
    }
    let case_sensitive = args.get("case_sensitive").and_then(|b| b.as_bool()).unwrap_or(false);
    let include = args.get("include").and_then(|i| i.as_str()).unwrap_or("");
    let base = match args.get("path").and_then(|p| p.as_str()) {
        Some(p) => match rel(&ctx.workspace, p) {
            Ok(b) => b,
            Err(e) => return plain(false, &e),
        },
        None => ctx.workspace.clone(),
    };
    let needle = if case_sensitive { pattern.to_string() } else { pattern.to_lowercase() };
    let mut out = String::new();
    let mut count = 0usize;
    walk(&base, &mut |p| {
        if count >= 200 {
            return;
        }
        let relp = p.strip_prefix(&base).map(|r| r.to_string_lossy().to_string()).unwrap_or_default();
        if !include.is_empty() && !glob_match(include, &relp.replace('\\', "/")) {
            return;
        }
        if is_probably_filename_binary(p) {
            return;
        }
        if let Ok(content) = std::fs::read_to_string(p) {
            for (i, line) in content.lines().enumerate() {
                let hay = if case_sensitive { line.to_string() } else { line.to_lowercase() };
                if hay.contains(&needle) {
                    out.push_str(&format!("{}:{}: {}\n", relp.replace('\\', "/"), i + 1, clip_chars(line.trim(), 200)));
                    count += 1;
                    if count >= 200 {
                        out.push_str("… (200 match limit)\n");
                        break;
                    }
                }
            }
        }
    });
    if out.is_empty() {
        plain(true, "(no matches)")
    } else {
        plain(true, out.trim_end())
    }
}

async fn exec_web_fetch(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    let url = args.get("url").and_then(|u| u.as_str()).unwrap_or("");
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return plain(false, "url must start with http:// or https://");
    }
    let resp = match ctx.client.get(url).timeout(Duration::from_secs(30)).send().await {
        Ok(r) => r,
        Err(e) => return plain(false, &format!("fetch failed: {}", e)),
    };
    let status = resp.status();
    let mime = resp
        .headers()
        .get("content-type")
        .and_then(|c| c.to_str().ok())
        .unwrap_or("")
        .to_string();
    if mime.starts_with("image/") {
        return plain(true, &format!("[{} is an image ({})] — fetch returned no text", url, mime));
    }
    let body = match resp.text().await {
        Ok(b) => b,
        Err(e) => return plain(false, &format!("read failed: {}", e)),
    };
    let text = html_to_text(&body);
    let out = clip_chars(&text, 40_000);
    if out.trim().is_empty() {
        plain(status.is_success(), &format!("[{}] (empty body, status {})", url, status))
    } else {
        plain(status.is_success(), &format!("[{} — {}]\n\n{}", url, status, out))
    }
}

async fn exec_web_search(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    if !ctx.web_search_enabled {
        return plain(false, "web_search is disabled in settings");
    }
    let query = args.get("query").and_then(|q| q.as_str()).unwrap_or("");
    if query.trim().is_empty() {
        return plain(false, "query is required");
    }
    // DuckDuckGo HTML endpoint (no key required)
    let resp = match ctx
        .client
        .post("https://html.duckduckgo.com/html/")
        .form(&[("q", query)])
        .header("User-Agent", "Mozilla/5.0 (compatible; CbmixAgent/1.0)")
        .timeout(Duration::from_secs(25))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return plain(false, &format!("search failed: {}", e)),
    };
    let body = match resp.text().await {
        Ok(b) => b,
        Err(e) => return plain(false, &format!("search read failed: {}", e)),
    };
    let results = parse_ddg(&body);
    if results.is_empty() {
        return plain(true, "(no results found)");
    }
    let mut out = String::new();
    for (i, r) in results.iter().take(8).enumerate() {
        out.push_str(&format!("{}. {}\n   {}\n   {}\n\n", i + 1, r.0, r.1, clip_chars(&r.2, 300)));
    }
    plain(true, out.trim_end())
}

fn exec_todo_write(args: &Value) -> ToolOutcome {
    let items_val = match args.get("items").and_then(|i| i.as_array()) {
        Some(a) => a.clone(),
        None => return plain(false, "items array is required"),
    };
    let mut items = Vec::new();
    for it in items_val {
        let content = it.get("content").and_then(|c| c.as_str()).unwrap_or("").trim().to_string();
        if content.is_empty() {
            continue;
        }
        let status = it.get("status").and_then(|s| s.as_str()).unwrap_or("pending").to_string();
        let priority = it.get("priority").and_then(|p| p.as_str()).map(|p| p.to_string());
        items.push(TodoItem { content, status, priority });
    }
    if items.is_empty() {
        return plain(false, "todo list cannot be empty");
    }
    ToolOutcome {
        ok: true,
        output: format!("todo list updated ({} items)", items.len()),
        images: vec![],
        todos: Some(items),
        plan: None,
        question: None,
        deliverables: None,
        session_list: None,
    }
}

fn exec_plan(args: &Value) -> ToolOutcome {
    let plan = args.get("plan").and_then(|p| p.as_str()).unwrap_or("").trim().to_string();
    if plan.is_empty() {
        return plain(false, "plan text is required");
    }
    ToolOutcome {
        ok: true,
        output: "plan submitted — waiting for user decision".into(),
        images: vec![],
        todos: None,
        plan: Some(plan),
        question: None,
        deliverables: None,
        session_list: None,
    }
}

fn exec_ask_user(args: &Value) -> ToolOutcome {
    let question = args.get("question").and_then(|q| q.as_str()).unwrap_or("").trim().to_string();
    if question.is_empty() {
        return plain(false, "question is required");
    }
    let options = args
        .get("options")
        .and_then(|o| o.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    ToolOutcome {
        ok: true,
        output: "question sent to user — waiting for answer".into(),
        images: vec![],
        todos: None,
        plan: None,
        question: Some((question, options)),
        deliverables: None,
        session_list: None,
    }
}

fn exec_skill(args: &Value) -> ToolOutcome {
    let name = args.get("name").and_then(|n| n.as_str()).unwrap_or("");
    if name.is_empty() {
        return plain(false, "skill name is required");
    }
    match crate::skills::load_skill(name) {
        Ok(content) => plain(true, &format!("[skill: {}]\n\n{}", name, content)),
        Err(e) => plain(false, &format!("skill not found: {}. Available: {}", e, crate::skills::list_names().join(", "))),
    }
}

async fn exec_mozhi(args: &Value, ctx: &ToolCtx<'_>) -> ToolOutcome {
    if !mozhi::is_available() {
        return plain(
            false,
            "Mozhi interpreter not found. Install it (https://github.com/crossberry-in/mozhi) or set MOZHI_BIN to the binary path. Cbmix ships Mozhi skills but executes them only when the interpreter is present.",
        );
    }
    let code = args.get("code").and_then(|c| c.as_str());
    let file = args.get("file").and_then(|f| f.as_str());
    let start = Instant::now();
    let result = if let Some(file) = file {
        let full = match rel(&ctx.workspace, file) {
            Ok(f) => f,
            Err(e) => return plain(false, &e),
        };
        if !full.exists() {
            return plain(false, &format!("script not found: {}", file));
        }
        mozhi::run_file(&full, Duration::from_secs(90)).await
    } else if let Some(code) = code {
        mozhi::run_code(code, &ctx.workspace, Duration::from_secs(90)).await
    } else {
        return plain(false, "pass `code` or `file`");
    };
    match result {
        Err(e) => plain(false, &format!("mozhi failed to run: {}", e)),
        Ok(out) => {
            let mut text = String::new();
            if !out.stdout.trim().is_empty() {
                text.push_str(&clip_chars(&out.stdout, 20_000));
            }
            if !out.stderr.trim().is_empty() {
                text.push_str("\n[stderr]\n");
                text.push_str(&clip_chars(&out.stderr, 5_000));
            }
            if text.trim().is_empty() {
                text = "(no output)".into();
            }
            text.push_str(&format!("\n[exit={} {}ms]", out.exit_code, start.elapsed().as_millis()));
            plain(out.exit_code == 0, &text)
        }
    }
}

fn exec_present(args: &Value) -> ToolOutcome {
    let files: Vec<String> = args
        .get("files")
        .and_then(|f| f.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    if files.is_empty() {
        return plain(false, "files list is required");
    }
    let note = args.get("note").and_then(|n| n.as_str()).unwrap_or("").to_string();
    ToolOutcome {
        ok: true,
        output: format!("deliverables declared: {}", files.join(", ")),
        images: vec![],
        todos: None,
        plan: None,
        question: None,
        deliverables: Some((files, note)),
        session_list: None,
    }
}

/* ------------------------------ helpers ---------------------------------- */

pub fn plain(ok: bool, text: &str) -> ToolOutcome {
    ToolOutcome {
        ok,
        output: text.to_string(),
        images: vec![],
        todos: None,
        plan: None,
        question: None,
        deliverables: None,
        session_list: None,
    }
}

fn clip_chars(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let c: Vec<char> = s.chars().take(n).collect();
        format!("{}\n…(truncated)", c.iter().collect::<String>())
    }
}

fn is_probably_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(4096)];
    sample.iter().filter(|&&b| b == 0).count() > 0
        || sample
            .iter()
            .filter(|&&b| b < 9 || (b > 13 && b < 32))
            .count()
            * 20
            > sample.len()
}

fn is_probably_filename_binary(p: &Path) -> bool {
    match std::fs::read(p) {
        Ok(b) => is_probably_binary(&b[..b.len().min(2048)]),
        Err(_) => true,
    }
}

fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub fn base64_encode(data: &[u8]) -> String {
    // Standard base64 without external crates.
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | (b[2] as u32);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn walk(dir: &Path, f: &mut dyn FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        // skip heavy/hidden dirs
        if path.is_dir() {
            if matches!(name.as_str(), ".git" | "node_modules" | "target" | "__pycache__" | ".venv" | "dist" | ".cache") {
                continue;
            }
            walk(&path, f);
        } else {
            f(&path);
        }
    }
}

/// Minimal glob matcher supporting **, * and ?.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pats: Vec<&str> = pattern.split('/').collect();
    let parts: Vec<&str> = text.split('/').collect();

    // fast path: no ** — segment count must match
    if !pats.iter().any(|p| *p == "**") {
        if pats.len() != parts.len() {
            return false;
        }
        return pats.iter().zip(parts.iter()).all(|(p, t)| seg_match(&p.chars().collect::<Vec<_>>(), &t.chars().collect::<Vec<_>>()));
    }
    recursive_glob(&pats, &parts)
}

/// Single-segment wildcard match (* and ?).
fn seg_match(seg: &[char], t: &[char]) -> bool {
    let (mut si, mut ti) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if si < seg.len() && (seg[si] == '?' || seg[si] == t[ti]) {
            si += 1;
            ti += 1;
        } else if si < seg.len() && seg[si] == '*' {
            star = Some((si, ti));
            si += 1;
        } else if let Some((s, t0)) = star {
            si = s + 1;
            ti = t0 + 1;
            star = Some((s, ti));
        } else {
            return false;
        }
    }
    while si < seg.len() && seg[si] == '*' {
        si += 1;
    }
    si == seg.len()
}

fn recursive_glob(pats: &[&str], parts: &[&str]) -> bool {
    if pats.is_empty() {
        return parts.is_empty();
    }
    let (p0, rest) = (pats[0], &pats[1..]);
    if p0 == "**" {
        // ** matches zero or more segments
        if recursive_glob(rest, parts) {
            return true;
        }
        for i in 0..parts.len() {
            if recursive_glob(pats, &parts[i + 1..]) {
                return true;
            }
        }
        return false;
    }
    if parts.is_empty() {
        return false;
    }
    if seg_match(&p0.chars().collect::<Vec<_>>(), &parts[0].chars().collect::<Vec<_>>()) {
        return recursive_glob(rest, &parts[1..]);
    }
    false
}

/// Very small HTML → text converter used by web_fetch.
pub fn html_to_text(html: &str) -> String {
    const BLOCK_TAGS: &[&str] = &[
        "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "br", "li", "tr",
        "table", "section", "article", "header", "footer", "ul", "ol", "pre",
        "blockquote", "hr", "form", "nav", "main", "aside",
    ];
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut in_script = false;
    let lower = html.to_lowercase();
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let low_rest = &lower[i..];
        if !in_tag && low_rest.starts_with("<script") {
            in_script = true;
            in_tag = true;
            i += 7;
            continue;
        }
        if in_script && low_rest.starts_with("</script") {
            in_script = false;
            in_tag = false;
            i += 8;
            continue;
        }
        if in_script {
            i += 1;
            continue;
        }
        match bytes[i] {
            b'<' => {
                in_tag = true;
                // block boundaries become newlines
                let after = &lower[i + 1..];
                let name: String = after
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                if BLOCK_TAGS.contains(&name.as_str()) {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push('\n');
                    }
                } else {
                    out.push(' ');
                }
                i += 1;
            }
            b'>' => {
                in_tag = false;
                i += 1;
            }
            _ => {
                if !in_tag {
                    out.push(bytes[i] as char);
                }
                i += 1;
            }
        }
    }
    // decode the few entities that matter
    out = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    // collapse blank runs
    let mut collapsed = String::with_capacity(out.len());
    let mut blanks = 0;
    for line in out.lines() {
        let t = line.trim();
        if t.is_empty() {
            blanks += 1;
            if blanks <= 2 {
                collapsed.push('\n');
            }
        } else {
            blanks = 0;
            collapsed.push_str(t);
            collapsed.push('\n');
        }
    }
    collapsed.trim().to_string()
}

/// Parse DuckDuckGo HTML results: (title, url, snippet).
pub fn parse_ddg(html: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for seg in html.split("result__a") {
        if out.len() >= 8 {
            break;
        }
        // href in the <a ... href="...">
        let href = match find_attr(seg, "href") {
            Some(h) => h,
            None => continue,
        };
        let url = normalize_ddg_url(&href);
        if url.is_empty() {
            continue;
        }
        // title is text until </a>
        let title_start = match seg.find('>') {
            Some(i) => i + 1,
            None => continue,
        };
        let title_raw = &seg[title_start..];
        let title_end = title_raw.find("</a>").map(|i| i).unwrap_or(title_raw.len());
        let title = html_to_text(&title_raw[..title_end]);
        if title.is_empty() {
            continue;
        }
        // snippet: first result__snippet block after this point
        let snippet = seg
            .find("result__snippet")
            .and_then(|i| {
                let s = &seg[i..];
                let start = s.find('>')? + 1;
                let end = s[start..].find("</a>").map(|e| start + e).unwrap_or(s.len());
                Some(html_to_text(&s[start..end]))
            })
            .unwrap_or_default();
        out.push((title, url, snippet));
    }
    out
}

fn find_attr(seg: &str, attr: &str) -> Option<String> {
    let needle = format!("{}=\"", attr);
    let i = seg.find(&needle)? + needle.len();
    let end = seg[i..].find('"')? + i;
    Some(seg[i..end].to_string())
}

fn normalize_ddg_url(u: &str) -> String {
    if let Some(rest) = u.strip_prefix("//duckduckgo.com/l/?uddg=") {
        let end = rest.find('&').unwrap_or(rest.len());
        let decoded = rest[..end]
            .replace("%3A", ":")
            .replace("%2F", "/")
            .replace("%3F", "?")
            .replace("%3D", "=")
            .replace("%26", "&");
        return decoded;
    }
    if u.starts_with("http://") || u.starts_with("https://") {
        return u.to_string();
    }
    String::new()
}

/// Attachment → provider Part list helper.
pub fn attachment_parts(att: &Attachment) -> Vec<Part> {
    let mut parts = Vec::new();
    if let Some(url) = &att.data_url {
        parts.push(Part::Image { data_url: url.clone() });
    }
    if let Some(text) = &att.text_preview {
        parts.push(Part::Text(format!("\n[attachment: {}]\n{}", att.name, text)));
    }
    if parts.is_empty() {
        parts.push(Part::Text(format!("\n[attachment: {} ({}, {} bytes)]", att.name, att.mime, att.size)));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_cases() {
        assert!(glob_match("*.rs", "main.rs"));
        assert!(!glob_match("*.rs", "src/main.rs"));
        assert!(glob_match("src/*.rs", "src/main.rs"));
        assert!(glob_match("src/**/*.rs", "src/a/b/c.rs"));
        assert!(glob_match("src/**/*.rs", "src/main.rs"));
        assert!(glob_match("**/*.json", "a/b/c.json"));
        assert!(!glob_match("**/*.json", "a/b/c.rs"));
        assert!(glob_match("test?.txt", "test1.txt"));
    }

    #[test]
    fn html_stripping() {
        let html = "<html><body><h1>Hi</h1><p>There &amp; here</p><script>bad()</script></body></html>";
        assert_eq!(html_to_text(html), "Hi\nThere & here");
    }

    #[test]
    fn base64_matches_known() {
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(base64_encode(b"hi"), "aGk=");
        assert_eq!(base64_encode(b"hi!"), "aGkh");
    }

    #[test]
    fn binary_detection() {
        assert!(is_probably_binary(&[0, 1, 2, 3, 0, 0]));
        assert!(!is_probably_binary(b"plain text file"));
    }
}
