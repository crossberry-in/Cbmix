//! App settings and provider credentials, persisted under `~/.cbmix`.
//!
//! - `settings.json` — user preferences (UI editable, PATCH-mergeable).
//! - `.credentials.json` — API keys per provider, written with mode 0600.

use crate::util::{credentials_path, settings_path, write_file_atomic};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

pub const PERMISSION_PRESETS: &[&str] = &[
    "read_only",
    "workspace_write",
    "auto",
    "danger_full_access",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DefaultModel {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
}

impl Default for DefaultModel {
    fn default() -> Self {
        DefaultModel {
            provider: String::new(),
            model: String::new(),
        }
    }
}

/// Everything the UI can tweak. `default_workspace` is a plain String so the
/// API layer can treat empty as unset.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub default_model: DefaultModel,
    pub default_workspace: String,
    /// Plan mode: agent must submit a plan for approval before editing.
    pub plan_mode: bool,
    /// Expose the `mozhi_run` tool (interpreter must also be present).
    pub mozhi_enabled: bool,
    /// Expose the `web_search` tool.
    pub web_search_enabled: bool,
    /// Forward reasoning deltas to the UI when the provider emits them.
    pub stream_reasoning: bool,
    /// read_only | workspace_write | auto | danger_full_access
    pub permission_preset: String,
    /// Safety cap on provider round-trips per user turn.
    pub max_tool_iterations: u32,
    /// Keep only the last N messages in provider context (0 = unlimited).
    pub context_cap_messages: u32,
    /// Theme preference (UI hint): "system" | "light" | "dark".
    pub theme: String,
    /// UI language: "en" | "zh".
    pub language: String,
    /// Enter key in the composer: "send" | "newline".
    pub enter_behavior: String,
    /// Expose the `todo_write` tool.
    pub todo_enabled: bool,
    /// Base font size in px for the UI (12..18).
    pub font_size: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            default_model: DefaultModel::default(),
            default_workspace: String::new(),
            plan_mode: false,
            mozhi_enabled: true,
            web_search_enabled: true,
            stream_reasoning: true,
            // "auto" mirrors the upstream harness default: shell runs inside
            // the workspace, destructive ops stay visible in the UI.
            permission_preset: "auto".into(),
            max_tool_iterations: 30,
            context_cap_messages: 0,
            theme: "system".into(),
            language: "en".into(),
            enter_behavior: "send".into(),
            todo_enabled: true,
            font_size: 14,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl SettingsStore {
    pub fn new() -> Self {
        Self::with_path(settings_path())
    }

    pub fn with_path(path: PathBuf) -> Self {
        SettingsStore { path, lock: Mutex::new(()) }
    }

    pub fn load(&self) -> AppSettings {
        let _guard = self.lock.lock().unwrap();
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => AppSettings::default(),
        }
    }

    /// Shallow JSON merge with light validation. Unknown keys are rejected so
    /// typos surface instead of silently doing nothing.
    pub fn patch(&self, patch: &Value) -> Result<AppSettings, String> {
        let _guard = self.lock.lock().unwrap();
        let mut current = match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str::<AppSettings>(&text).unwrap_or_default(),
            Err(_) => AppSettings::default(),
        };
        let obj = patch
            .as_object()
            .ok_or_else(|| "settings patch must be a JSON object".to_string())?;
        for (k, v) in obj {
            match k.as_str() {
                "default_model" => {
                    let dm: DefaultModel = serde_json::from_value(v.clone())
                        .map_err(|e| format!("default_model: {}", e))?;
                    current.default_model = dm;
                }
                "default_workspace" => {
                    current.default_workspace = v.as_str().unwrap_or("").to_string();
                }
                "plan_mode" => {
                    current.plan_mode = v.as_bool().ok_or("plan_mode must be a boolean")?;
                }
                "mozhi_enabled" => {
                    current.mozhi_enabled = v.as_bool().ok_or("mozhi_enabled must be a boolean")?;
                }
                "web_search_enabled" => {
                    current.web_search_enabled =
                        v.as_bool().ok_or("web_search_enabled must be a boolean")?;
                }
                "todo_enabled" => {
                    current.todo_enabled = v.as_bool().ok_or("todo_enabled must be a boolean")?;
                }
                "stream_reasoning" => {
                    current.stream_reasoning =
                        v.as_bool().ok_or("stream_reasoning must be a boolean")?;
                }
                "permission_preset" => {
                    let s = v.as_str().ok_or("permission_preset must be a string")?;
                    if !PERMISSION_PRESETS.contains(&s) {
                        return Err(format!(
                            "permission_preset must be one of: {}",
                            PERMISSION_PRESETS.join(", ")
                        ));
                    }
                    current.permission_preset = s.to_string();
                }
                "max_tool_iterations" => {
                    let n = v.as_u64().ok_or("max_tool_iterations must be a number")?;
                    current.max_tool_iterations = n.clamp(1, 200) as u32;
                }
                "context_cap_messages" => {
                    let n = v.as_u64().ok_or("context_cap_messages must be a number")?;
                    current.context_cap_messages = n.min(10_000) as u32;
                }
                "theme" => {
                    let s = v.as_str().ok_or("theme must be a string")?;
                    if !matches!(s, "system" | "light" | "dark") {
                        return Err("theme must be system | light | dark".into());
                    }
                    current.theme = s.to_string();
                }
                "language" => {
                    let s = v.as_str().ok_or("language must be a string")?.to_string();
                    if s.len() > 8 || s.contains(char::is_whitespace) {
                        return Err("language must be a short tag like en or zh".into());
                    }
                    current.language = s;
                }
                "enter_behavior" => {
                    let s = v.as_str().ok_or("enter_behavior must be a string")?;
                    if !matches!(s, "send" | "newline") {
                        return Err("enter_behavior must be send | newline".into());
                    }
                    current.enter_behavior = s.to_string();
                }
                "font_size" => {
                    let n = v.as_u64().ok_or("font_size must be a number")?;
                    current.font_size = n.clamp(12, 18) as u32;
                }
                other => return Err(format!("unknown setting '{}'", other)),
            }
        }
        let text = serde_json::to_string_pretty(&current).map_err(|e| e.to_string())?;
        write_file_atomic(&self.path, text.as_bytes(), false)
            .map_err(|e| format!("write settings: {}", e))?;
        Ok(current)
    }
}

/* ------------------------------ credentials -------------------------------- */

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CredentialEntry {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub base_url: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CredentialFile {
    #[serde(flatten)]
    providers: BTreeMap<String, CredentialEntry>,
}

pub struct CredentialStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl CredentialStore {
    pub fn new() -> Self {
        Self::with_path(credentials_path())
    }

    pub fn with_path(path: PathBuf) -> Self {
        CredentialStore { path, lock: Mutex::new(()) }
    }

    fn read(&self) -> CredentialFile {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => CredentialFile::default(),
        }
    }

    fn write(&self, file: &CredentialFile) -> Result<(), String> {
        let text = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
        // mode 0600: this file holds API keys
        write_file_atomic(&self.path, text.as_bytes(), true)
            .map_err(|e| format!("write credentials: {}", e))
    }

    pub fn get(&self, provider_id: &str) -> Option<CredentialEntry> {
        let _guard = self.lock.lock().unwrap();
        self.read().providers.get(provider_id).cloned()
    }

    pub fn set(&self, provider_id: &str, entry: CredentialEntry) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        let mut file = self.read();
        file.providers.insert(provider_id.to_string(), entry);
        self.write(&file)
    }

    pub fn unset(&self, provider_id: &str) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        let mut file = self.read();
        file.providers.remove(provider_id);
        self.write(&file)
    }

    /// provider id -> configured? (a non-empty stored API key)
    pub fn describe(&self) -> std::collections::HashMap<String, bool> {
        let _guard = self.lock.lock().unwrap();
        self.read()
            .providers
            .iter()
            .map(|(k, v)| (k.clone(), !v.api_key.trim().is_empty()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> (SettingsStore, PathBuf) {
        let p = std::env::temp_dir().join(format!("cbmix-set-{}.json", crate::util::new_id("s")));
        (SettingsStore::with_path(p.clone()), p)
    }

    #[test]
    fn defaults_and_patch() {
        let (store, path) = tmp();
        let s = store.load();
        assert_eq!(s.permission_preset, "auto");
        assert!(s.mozhi_enabled);

        let patched = store
            .patch(&serde_json::json!({
                "plan_mode": true,
                "default_model": {"provider": "openai", "model": "gpt-5.2"},
                "max_tool_iterations": 5
            }))
            .unwrap();
        assert!(patched.plan_mode);
        assert_eq!(patched.default_model.provider, "openai");
        assert_eq!(patched.max_tool_iterations, 5);

        // reload from disk
        let reloaded = store.load();
        assert_eq!(reloaded.default_model.model, "gpt-5.2");

        // invalid preset rejected
        assert!(store.patch(&serde_json::json!({"permission_preset": "yolo"})).is_err());
        // unknown key rejected
        assert!(store.patch(&serde_json::json!({"nonsense": 1})).is_err());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn credentials_roundtrip() {
        let p = std::env::temp_dir().join(format!("cbmix-cred-{}.json", crate::util::new_id("c")));
        let store = CredentialStore::with_path(p.clone());
        assert!(store.get("deepseek").is_none());
        store
            .set("deepseek", CredentialEntry { api_key: "sk-x".into(), base_url: None })
            .unwrap();
        let e = store.get("deepseek").unwrap();
        assert_eq!(e.api_key, "sk-x");
        let desc = store.describe();
        assert_eq!(desc.get("deepseek"), Some(&true));
        store.unset("deepseek").unwrap();
        assert!(store.get("deepseek").is_none());
        let _ = fs::remove_file(p);
    }
}
