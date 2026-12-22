//! Session persistence: append-only JSONL logs per workspace, mirroring the
//! layout of the upstream harness (`~/.cbmix/sessions/<project>/<id>/`).

use crate::util::{new_id, now_ms, sessions_dir, slugify, write_file_atomic};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const SESSION_FORMAT_VERSION: u32 = 1;

/// First line of every session file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionHeader {
    pub kind: String, // "header"
    pub version: u32,
    pub id: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub unread: bool,
    /// "main" | "subagent" | "fork"
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub parent_session: Option<String>,
    #[serde(default)]
    pub auto_title: bool,
}

/// One todo item of the session checklist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TodoItem {
    pub content: String,
    pub status: String, // pending | in_progress | completed | cancelled
    #[serde(default)]
    pub priority: Option<String>,
}

/// Attachment reference attached to a user event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    /// data URL for images (inlined at provider call time), path for others
    #[serde(default)]
    pub data_url: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub text_preview: Option<String>,
}

/// Flat, extensible event record. One JSONL line per event.
/// `kind` drives interpretation:
/// user | assistant | reasoning | tool_call | tool_result | todo | title |
/// model | approval_request | approval_response | question | answer |
/// plan | plan_decision | error | usage | deliverable | system
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub ts: i64,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<TodoItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Event {
    pub fn new(kind: &str) -> Self {
        Event {
            id: new_id("ev"),
            ts: now_ms(),
            kind: kind.to_string(),
            text: None,
            call_id: None,
            name: None,
            args: None,
            ok: None,
            output: None,
            duration_ms: None,
            items: None,
            attachments: None,
            provider: None,
            model: None,
            input_tokens: None,
            output_tokens: None,
            state: None,
            approved: None,
            question: None,
            options: None,
            answer: None,
            files: None,
            note: None,
            title: None,
        }
    }
}

/// A whole loaded session: header + ordered events + derived todo state.
#[derive(Debug, Clone)]
pub struct LoadedSession {
    pub header: SessionHeader,
    pub events: Vec<Event>,
    pub todos: Vec<TodoItem>,
}

pub struct SessionStore {
    root: PathBuf,
    lock: Mutex<()>,
}

#[derive(Debug)]
pub struct SessionStoreError(pub String);
impl std::fmt::Display for SessionStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "session store: {}", self.0)
    }
}
impl std::error::Error for SessionStoreError {}

impl SessionStore {
    pub fn new() -> Self {
        Self::with_root(sessions_dir())
    }

    pub fn with_root(root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&root);
        SessionStore {
            root,
            lock: Mutex::new(()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn project_dir(&self, cwd: Option<&str>) -> PathBuf {
        match cwd {
            Some(c) if !c.trim().is_empty() => {
                let slug = slugify(&last_segment(c));
                // include a short hash so different paths with the same
                // folder name never collide
                let h = short_hash(c);
                self.root.join(format!("{}-{}", slug, h))
            }
            _ => self.root.join("default"),
        }
    }

    fn session_dir(&self, cwd: Option<&str>, id: &str) -> PathBuf {
        self.project_dir(cwd).join(id)
    }

    fn session_file(&self, cwd: Option<&str>, id: &str) -> PathBuf {
        self.session_dir(cwd, id)
            .join(format!("session.v{}.jsonl", SESSION_FORMAT_VERSION))
    }

    pub fn create(&self, cwd: Option<&str>, origin: &str, parent: Option<&str>) -> Result<SessionHeader, SessionStoreError> {
        let _guard = self.lock.lock().unwrap();
        let id = new_id("s");
        let now = now_ms();
        let header = SessionHeader {
            kind: "header".into(),
            version: SESSION_FORMAT_VERSION,
            id: id.clone(),
            created_at: now,
            updated_at: now,
            title: None,
            cwd: cwd.map(|c| c.to_string()),
            provider: None,
            model: None,
            archived: false,
            pinned: false,
            unread: false,
            origin: Some(origin.to_string()),
            parent_session: parent.map(|p| p.to_string()),
            auto_title: true,
        };
        let dir = self.session_dir(cwd, &id);
        fs::create_dir_all(&dir)
            .map_err(|e| SessionStoreError(format!("create session dir: {}", e)))?;
        let line = serde_json::to_string(&header)
            .map_err(|e| SessionStoreError(e.to_string()))?;
        fs::write(self.session_file(cwd, &id), line + "\n")
            .map_err(|e| SessionStoreError(format!("write session file: {}", e)))?;
        Ok(header)
    }

    /// Create a forked copy of `src` containing events up to `at_event`
    /// (inclusive when Some). Returns the new header.
    pub fn fork(
        &self,
        src_id: &str,
        at_event: Option<usize>,
    ) -> Result<SessionHeader, SessionStoreError> {
        let loaded = self.load(src_id)?;
        let cwd = loaded.header.cwd.clone();
        let new = self.create(cwd.as_deref(), "fork", Some(src_id))?;
        let keep: Vec<&Event> = loaded
            .events
            .iter()
            .take(at_event.map(|n| n + 1).unwrap_or(loaded.events.len()))
            .collect();
        let mut buf = String::new();
        for ev in keep {
            buf.push_str(&serde_json::to_string(ev).map_err(|e| SessionStoreError(e.to_string()))?);
            buf.push('\n');
        }
        if !buf.is_empty() {
            let file = self.session_file(new.cwd.as_deref(), &new.id);
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(file)
                .map_err(|e| SessionStoreError(e.to_string()))?;
            use std::io::Write;
            f.write_all(buf.as_bytes())
                .map_err(|e| SessionStoreError(e.to_string()))?;
        }
        Ok(new)
    }

    pub fn append(&self, header_id: &str, ev: &Event) -> Result<(), SessionStoreError> {
        let _guard = self.lock.lock().unwrap();
        let (cwd, file) = self.locate(header_id)?;
        let line = serde_json::to_string(ev).map_err(|e| SessionStoreError(e.to_string()))?;
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .map_err(|e| SessionStoreError(format!("open session: {}", e)))?;
        f.write_all((line + "\n").as_bytes())
            .map_err(|e| SessionStoreError(format!("append session: {}", e)))?;
        self.touch_header_unlocked(&cwd, header_id, |h| {
            h.updated_at = now_ms();
        })?;
        Ok(())
    }

    pub fn update_header<F: FnOnce(&mut SessionHeader)>(
        &self,
        id: &str,
        f: F,
    ) -> Result<SessionHeader, SessionStoreError> {
        let _guard = self.lock.lock().unwrap();
        let (cwd, _) = self.locate(id)?;
        self.touch_header_unlocked(&cwd, id, f)
    }

    fn touch_header_unlocked<F: FnOnce(&mut SessionHeader)>(
        &self,
        cwd: &Option<String>,
        id: &str,
        f: F,
    ) -> Result<SessionHeader, SessionStoreError> {
        let file = self.session_file(cwd.as_deref(), id);
        let content =
            fs::read_to_string(&file).map_err(|e| SessionStoreError(format!("read session: {}", e)))?;
        let mut lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
        if lines.is_empty() {
            return Err(SessionStoreError("empty session file".into()));
        }
        let mut header: SessionHeader = serde_json::from_str(&lines[0])
            .map_err(|e| SessionStoreError(format!("parse header: {}", e)))?;
        f(&mut header);
        header.updated_at = now_ms();
        lines[0] = serde_json::to_string(&header).map_err(|e| SessionStoreError(e.to_string()))?;
        write_file_atomic(&file, (lines.join("\n") + "\n").as_bytes(), false)
            .map_err(|e| SessionStoreError(format!("write session: {}", e)))?;
        Ok(header)
    }

    /// Find (cwd, file) for a session id by scanning project dirs.
    fn locate(&self, id: &str) -> Result<(Option<String>, PathBuf), SessionStoreError> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(&self.root)
            .map_err(|e| SessionStoreError(format!("read sessions root: {}", e)))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            let sess = dir.join(id);
            if sess.is_dir() {
                for fname in [
                    format!("session.v{}.jsonl", SESSION_FORMAT_VERSION),
                    "session.v1.jsonl".into(),
                ] {
                    let f = sess.join(&fname);
                    if f.exists() {
                        let header = self.read_header(&f)?;
                        return Ok((header.cwd, f));
                    }
                }
            }
        }
        Err(SessionStoreError(format!("session {} not found", id)))
    }

    fn read_header(&self, file: &Path) -> Result<SessionHeader, SessionStoreError> {
        let content = fs::read_to_string(file)
            .map_err(|e| SessionStoreError(format!("read {}: {}", file.display(), e)))?;
        let first = content.lines().next().unwrap_or("");
        serde_json::from_str(first).map_err(|e| SessionStoreError(format!("bad header: {}", e)))
    }

    pub fn load(&self, id: &str) -> Result<LoadedSession, SessionStoreError> {
        let (_cwd, file) = self.locate(id)?;
        let content =
            fs::read_to_string(&file).map_err(|e| SessionStoreError(format!("read: {}", e)))?;
        let mut lines = content.lines();
        let first = lines.next().unwrap_or("");
        let header: SessionHeader = serde_json::from_str(first)
            .map_err(|e| SessionStoreError(format!("bad header: {}", e)))?;
        let mut events = Vec::new();
        let mut todos = Vec::new();
        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Event>(line) {
                Ok(ev) => {
                    if ev.kind == "todo" {
                        if let Some(items) = ev.items.clone() {
                            todos = items;
                        }
                    }
                    events.push(ev);
                }
                Err(_) => continue, // skip corrupt lines, log-friendly
            }
        }
        Ok(LoadedSession {
            header,
            events,
            todos,
        })
    }

    pub fn list(&self, include_archived: bool) -> Result<Vec<SessionHeader>, SessionStoreError> {
        let _guard = self.lock.lock().unwrap();
        let mut out = Vec::new();
        let mut dirs: Vec<PathBuf> = fs::read_dir(&self.root)
            .map_err(|e| SessionStoreError(format!("read root: {}", e)))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            let mut sess_dirs: Vec<PathBuf> = fs::read_dir(&dir)
                .map_err(|e| SessionStoreError(format!("read {}: {}", dir.display(), e)))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect();
            sess_dirs.sort();
            for sess in sess_dirs {
                for fname in [format!("session.v{}.jsonl", SESSION_FORMAT_VERSION), "session.v1.jsonl".into()] {
                    let f = sess.join(&fname);
                    if f.exists() {
                        if let Ok(header) = self.read_header(&f) {
                            if include_archived || !header.archived {
                                out.push(header);
                            }
                        }
                        break;
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.updated_at.cmp(&a.updated_at))
        });
        Ok(out)
    }

    pub fn delete(&self, id: &str) -> Result<(), SessionStoreError> {
        let _guard = self.lock.lock().unwrap();
        let (cwd, file) = self.locate(id)?;
        let dir = file.parent().unwrap().to_path_buf();
        let _ = cwd;
        fs::remove_dir_all(&dir).map_err(|e| SessionStoreError(format!("delete: {}", e)))
    }

    /// Latest todo list for a session.
    pub fn todos(&self, id: &str) -> Result<Vec<TodoItem>, SessionStoreError> {
        Ok(self.load(id)?.todos)
    }

    /// Append the derived "workspace changed files" summary for deliverables.
    pub fn deliverable_files(&self, id: &str) -> Vec<String> {
        let mut files = BTreeMap::new();
        if let Ok(loaded) = self.load(id) {
            for ev in &loaded.events {
                if ev.kind == "tool_result" && ev.ok == Some(true) {
                    if let Some(name) = &ev.name {
                        if matches!(name.as_str(), "write" | "edit" | "apply_patch") {
                            if let Some(out) = &ev.output {
                                // tools print the path on the first line
                                if let Some(first) = out.lines().next() {
                                    let p = first
                                        .trim_start_matches("written: ")
                                        .trim_start_matches("edited: ")
                                        .trim_start_matches("patched: ")
                                        .trim()
                                        .to_string();
                                    if !p.is_empty() && p.len() < 400 {
                                        files.insert(p, ());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        files.keys().cloned().collect()
    }
}

fn last_segment(p: &str) -> &str {
    let p = p.trim_end_matches(['/', '\\']);
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

fn short_hash(s: &str) -> String {
    // FNV-1a 32-bit
    let mut h: u32 = 0x811c9dc5;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    format!("{:08x}", h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_root() -> PathBuf {
        let d = std::env::temp_dir().join(format!("cbmix-test-{}", new_id("t")));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn create_append_load_fork() {
        let root = tmp_root();
        let store = SessionStore::with_root(root.clone());
        let h = store.create(Some("/tmp/demo"), "main", None).unwrap();
        let mut ev = Event::new("user");
        ev.text = Some("hello".into());
        store.append(&h.id, &ev).unwrap();
        let mut ev2 = Event::new("assistant");
        ev2.text = Some("hi there".into());
        store.append(&h.id, &ev2).unwrap();

        let loaded = store.load(&h.id).unwrap();
        assert_eq!(loaded.events.len(), 2);
        assert_eq!(loaded.header.cwd.as_deref(), Some("/tmp/demo"));

        let fork = store.fork(&h.id, Some(0)).unwrap();
        let lf = store.load(&fork.id).unwrap();
        assert_eq!(lf.events.len(), 1);
        assert_eq!(lf.header.parent_session.as_deref(), Some(h.id.as_str()));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rename_and_list() {
        let root = tmp_root();
        let store = SessionStore::with_root(root.clone());
        let h = store.create(Some("/tmp/demo"), "main", None).unwrap();
        store
            .update_header(&h.id, |hh| {
                hh.title = Some("Renamed".into());
                hh.auto_title = false;
            })
            .unwrap();
        let all = store.list(true).unwrap();
        assert!(all.iter().any(|x| x.title.as_deref() == Some("Renamed")));
        let _ = fs::remove_dir_all(root);
    }
}
