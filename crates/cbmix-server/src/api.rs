//! HTTP API handlers. JSON in/out; one SSE endpoint for live session events.

use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use cbmix_core::session::{Attachment, Event, SessionHeader};
use cbmix_core::settings::{AppSettings, CredentialEntry};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use futures_util::StreamExt;

pub fn ok_json(v: Value) -> Response {
    (StatusCode::OK, Json(v)).into_response()
}

pub fn err_json(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({"error": msg.into()}))).into_response()
}

type ApiResult = Result<Response, Response>;

/* --------------------------------- meta ---------------------------------- */

pub async fn health() -> Response {
    ok_json(json!({"ok": true}))
}

pub async fn version(State(state): State<Arc<AppState>>) -> Response {
    let mozhi = cbmix_core::mozhi::version().await;
    ok_json(json!({
        "version": cbmix_core::VERSION,
        "platform": platform(),
        "home": cbmix_core::util::home_dir().display().to_string(),
        "started_at": state.started_at,
        "mozhi": {
            "available": cbmix_core::mozhi::is_available(),
            "version": mozhi,
        },
        "auth": state.token.is_some(),
    }))
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") { "macos-arm64" } else { "macos-x86_64" }
    } else if cfg!(windows) {
        "windows-x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "linux-aarch64"
    } else {
        "linux-x86_64"
    }
}

/* -------------------------------- settings -------------------------------- */

pub async fn get_settings(State(state): State<Arc<AppState>>) -> Response {
    let s: AppSettings = state.settings.load();
    ok_json(serde_json::to_value(&s).unwrap_or(json!({})))
}

pub async fn patch_settings(State(state): State<Arc<AppState>>, Json(patch): Json<Value>) -> ApiResult {
    match state.settings.patch(&patch) {
        Ok(s) => Ok(ok_json(serde_json::to_value(&s).unwrap_or(json!({})))),
        Err(e) => Err(err_json(StatusCode::BAD_REQUEST, e)),
    }
}

/* ------------------------------- providers -------------------------------- */

pub async fn list_providers(State(state): State<Arc<AppState>>) -> Response {
    let configured = state.credentials.describe();
    let providers: Vec<Value> = cbmix_core::catalog::CATALOG
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "display_name": p.display_name,
                "protocol": p.protocol.as_str(),
                "base_url": p.base_url,
                "signup_url": p.signup_url,
                "docs_url": p.docs_url,
                "env_key": p.env_key,
                "default_models": p.default_models,
                "no_key_needed": p.no_key_needed,
                "stream_usage": p.stream_usage,
                "notes": p.notes,
                "configured": configured.get(p.id).copied().unwrap_or(false),
                "env_present": cbmix_core::catalog::env_key_present(p),
                "base_url_override": state.credentials.get(p.id).and_then(|c| c.base_url),
            })
        })
        .collect();
    ok_json(json!({"providers": providers}))
}

pub async fn set_key(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    if cbmix_core::catalog::find(&id).is_none() {
        return Err(err_json(StatusCode::NOT_FOUND, format!("unknown provider {}", id)));
    }
    let api_key = body.get("api_key").and_then(|k| k.as_str()).unwrap_or("").trim().to_string();
    let base_url = body
        .get("base_url")
        .and_then(|b| b.as_str())
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty());
    let entry = CredentialEntry { api_key, base_url };
    state.credentials.set(&id, entry).map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(ok_json(json!({"ok": true, "provider": id})))
}

pub async fn unset_key(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    match state.credentials.unset(&id) {
        Ok(_) => Ok(ok_json(json!({"ok": true}))),
        Err(e) => Err(err_json(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

pub async fn provider_models(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    let spec = cbmix_core::catalog::find(&id)
        .cloned()
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, format!("unknown provider {}", id)))?;
    let stored = state.credentials.get(&id);
    let api_key = stored
        .as_ref()
        .and_then(|e| if e.api_key.trim().is_empty() { None } else { Some(e.api_key.clone()) })
        .unwrap_or_else(|| std::env::var(&spec.env_key).unwrap_or_default());
    let base_url = stored
        .as_ref()
        .and_then(|e| e.base_url.clone())
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| spec.base_url.to_string());

    let result = match spec.protocol {
        cbmix_core::catalog::Protocol::OpenaiCompletions => {
            let url = format!("{}/models", base_url.trim_end_matches('/'));
            state
                .agent
                .client
                .get(&url)
                .header("Authorization", format!("Bearer {}", if api_key.is_empty() { "no-key" } else { &api_key }))
                .timeout(std::time::Duration::from_secs(15))
                .send()
                .await
        }
        cbmix_core::catalog::Protocol::AnthropicMessages => {
            let url = format!("{}/v1/models", base_url.trim_end_matches('/'));
            state
                .agent
                .client
                .get(&url)
                .header("x-api-key", if api_key.is_empty() { "no-key" } else { &api_key })
                .header("anthropic-version", "2023-06-01")
                .timeout(std::time::Duration::from_secs(15))
                .send()
                .await
        }
        cbmix_core::catalog::Protocol::GoogleGenerativeAi => {
            let url = format!(
                "{}/v1beta/models?key={}",
                base_url.trim_end_matches('/'),
                if api_key.is_empty() { "no-key" } else { &api_key }
            );
            state.agent.client.get(&url).timeout(std::time::Duration::from_secs(15)).send().await
        }
    };
    let resp = match result {
        Ok(r) => r,
        Err(e) => return Err(err_json(StatusCode::BAD_GATEWAY, format!("fetch models failed: {}", e))),
    };
    let status = resp.status();
    let body: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => return Err(err_json(StatusCode::BAD_GATEWAY, format!("bad models response: {}", e))),
    };
    if !status.is_success() {
        return Err(err_json(StatusCode::BAD_GATEWAY, format!("provider returned {}: {}", status, body)));
    }
    // normalize the three shapes into a list of ids
    let mut ids: Vec<String> = Vec::new();
    if let Some(arr) = body.get("data").and_then(|d| d.as_array()) {
        for item in arr {
            if let Some(idv) = item.get("id").and_then(|i| i.as_str()) {
                ids.push(idv.to_string());
            }
        }
    } else if let Some(arr) = body.get("models").and_then(|d| d.as_array()) {
        for item in arr {
            let name = item
                .get("name")
                .and_then(|n| n.as_str())
                .map(|n| n.trim_start_matches("models/").to_string())
                .or_else(|| item.get("modelId").and_then(|n| n.as_str()).map(|s| s.to_string()));
            if let Some(n) = name {
                ids.push(n);
            }
        }
    }
    ids.sort();
    Ok(ok_json(json!({"provider": id, "models": ids})))
}

pub async fn models_catalog(State(state): State<Arc<AppState>>) -> Response {
    let settings = state.settings.load();
    let configured = state.credentials.describe();
    let providers: Vec<Value> = cbmix_core::catalog::CATALOG
        .iter()
        .filter(|p| {
            configured.get(p.id).copied().unwrap_or(false)
                || p.no_key_needed
                || cbmix_core::catalog::env_key_present(p)
        })
        .map(|p| json!({"id": p.id, "display_name": p.display_name, "models": p.default_models}))
        .collect();
    ok_json(json!({
        "default": {
            "provider": settings.default_model.provider,
            "model": settings.default_model.model,
        },
        "providers": providers,
    }))
}

/* -------------------------------- sessions -------------------------------- */

pub async fn create_session(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> ApiResult {
    let cwd = body
        .get("workspace")
        .and_then(|w| w.as_str())
        .map(|s| s.to_string())
        .or_else(|| state.settings.load().default_workspace.into_option())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().display().to_string());
    let header = state
        .store
        .create(Some(&cwd), "main", None)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(serde_json::to_value(&header).unwrap_or(json!({}))))
}

trait OptionStringExt {
    fn into_option(self) -> Option<String>;
}
impl OptionStringExt for String {
    fn into_option(self) -> Option<String> {
        if self.trim().is_empty() { None } else { Some(self) }
    }
}

pub async fn list_sessions(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult {
    let include_archived = q.get("archived").map(|v| v == "1" || v == "true").unwrap_or(false);
    let list = state
        .store
        .list(include_archived)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let items: Vec<Value> = list
        .into_iter()
        .map(|h| serde_json::to_value(&h).unwrap_or(json!({})))
        .collect();
    Ok(ok_json(json!({"sessions": items})))
}

pub async fn get_session(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    let loaded = state
        .store
        .load(&id)
        .map_err(|e| err_json(StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(ok_json(json!({
        "header": serde_json::to_value(&loaded.header).unwrap_or(json!({})),
        "events": loaded.events.iter().map(|e| serde_json::to_value(e).unwrap_or(json!({}))).collect::<Vec<_>>(),
        "todos": loaded.todos,
    })))
}

pub async fn patch_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    let title = body.get("title").and_then(|t| t.as_str()).map(|s| s.to_string());
    let archived = body.get("archived").and_then(|b| b.as_bool());
    let pinned = body.get("pinned").and_then(|b| b.as_bool());
    let unread = body.get("unread").and_then(|b| b.as_bool());
    let provider = body.get("provider").and_then(|t| t.as_str()).map(|s| s.to_string());
    let model = body.get("model").and_then(|t| t.as_str()).map(|s| s.to_string());
    let header = state
        .store
        .update_header(&id, |h| {
            if let Some(t) = &title {
                h.title = Some(t.clone());
                h.auto_title = false;
            }
            if let Some(v) = archived {
                h.archived = v;
            }
            if let Some(v) = pinned {
                h.pinned = v;
            }
            if let Some(v) = unread {
                h.unread = v;
            }
            if let Some(p) = &provider {
                h.provider = Some(p.clone());
            }
            if let Some(m) = &model {
                h.model = Some(m.clone());
            }
        })
        .map_err(|e| err_json(StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(ok_json(serde_json::to_value(&header).unwrap_or(json!({}))))
}

pub async fn delete_session(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    state
        .store
        .delete(&id)
        .map_err(|e| err_json(StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(ok_json(json!({"ok": true})))
}

pub async fn fork_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    let at = body.get("at_event").and_then(|a| a.as_u64()).map(|n| n as usize);
    let header = state
        .store
        .fork(&id, at)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(ok_json(serde_json::to_value(&header).unwrap_or(json!({}))))
}

pub async fn prompt(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    let text = body.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
    if text.trim().is_empty() && body.get("attachments").is_none() {
        return Err(err_json(StatusCode::BAD_REQUEST, "text is required"));
    }
    // resolve attachments
    let mut attachments: Vec<Attachment> = Vec::new();
    if let Some(arr) = body.get("attachments").and_then(|a| a.as_array()) {
        let map = state.attachments.lock().unwrap();
        for aid in arr.iter().filter_map(|x| x.as_str()) {
            if let Some(att) = map.get(aid) {
                attachments.push(att.clone());
            }
        }
    }

    let state2 = state.clone();
    let id2 = id.clone();
    tokio::spawn(async move {
        if let Err(e) = state2.agent.run_turn(&id2, &text, attachments, 0).await {
            // errors raised before the stream loop (e.g. no model configured)
            // never reach run_turn's own persist path — record + push here
            let mut ev = Event::new("error");
            ev.text = Some(e);
            let _ = state2.store.append(&id2, &ev);
            state2.agent.push(&id2, ev);
            let _ = state2;
        }
    });
    Ok(ok_json(json!({"ok": true, "session": id})))
}

pub async fn stop(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    state.agent.stop(&id);
    Ok(ok_json(json!({"ok": true})))
}

pub async fn approve(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    let call_id = body.get("call_id").and_then(|c| c.as_str()).unwrap_or("").to_string();
    let approved = body.get("approved").and_then(|b| b.as_bool()).unwrap_or(false);
    let _ = id;
    state.agent.approve(&call_id, approved);
    Ok(ok_json(json!({"ok": true})))
}

pub async fn answer(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    let qid = body.get("question_id").and_then(|c| c.as_str()).unwrap_or("").to_string();
    let answer = body.get("answer").and_then(|c| c.as_str()).unwrap_or("").to_string();
    let _ = id;
    state.agent.answer(&qid, &answer);
    Ok(ok_json(json!({"ok": true})))
}

pub async fn plan_decision(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    let approved = body.get("approved").and_then(|b| b.as_bool()).unwrap_or(false);
    state.agent.decide_plan(&id, approved);
    Ok(ok_json(json!({"ok": true})))
}

pub async fn stream(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> ApiResult {
    // snapshot first, then live events
    let loaded = state
        .store
        .load(&id)
        .map_err(|e| err_json(StatusCode::NOT_FOUND, e.to_string()))?;
    let rx = state.agent.subscribe(&id);

    let header_val = serde_json::to_value(&loaded.header).unwrap_or(json!({}));
    let events_val: Vec<Value> = loaded
        .events
        .iter()
        .map(|e| serde_json::to_value(e).unwrap_or(json!({})))
        .collect();
    let todos_val = serde_json::to_value(&loaded.todos).unwrap_or(json!([]));

    let stream = futures_util::stream::once(async move {
        let ev: Result<SseEvent, Infallible> = Ok(SseEvent::default()
            .event("snapshot")
            .data(json!({"header": header_val, "events": events_val, "todos": todos_val}).to_string()));
        ev
    })
    .chain(futures_util::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let kind = ev.kind.clone();
                    let data = serde_json::to_string(&ev).unwrap_or_default();
                    return Some((
                        Ok(SseEvent::default().event(kind).data(data)),
                        rx,
                    ));
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    return None;
                }
            }
        }
    }));

    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

pub async fn export_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult {
    let loaded = state
        .store
        .load(&id)
        .map_err(|e| err_json(StatusCode::NOT_FOUND, e.to_string()))?;
    let format = q.get("format").map(|s| s.as_str()).unwrap_or("markdown");
    match format {
        "json" => {
            let v = json!({
                "header": serde_json::to_value(&loaded.header).unwrap_or(json!({})),
                "events": loaded.events.iter().map(|e| serde_json::to_value(e).unwrap_or(json!({}))).collect::<Vec<_>>(),
            });
            Ok(([(axum::http::header::CONTENT_TYPE, "application/json; charset=utf-8")], v.to_string()).into_response())
        }
        _ => {
            let md = session_markdown(&loaded.header, &loaded.events);
            Ok((
                [
                    (axum::http::header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
                    (
                        axum::http::header::CONTENT_DISPOSITION,
                        &format!("attachment; filename=\"cbmix-{}.md\"", id),
                    ),
                ],
                md,
            )
                .into_response())
        }
    }
}

fn session_markdown(header: &SessionHeader, events: &[Event]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# {}\n\n- Session: {}\n- Created: {}\n- Workspace: {}\n- Provider: {} / {}\n\n---\n\n",
        header.title.as_deref().unwrap_or("Cbmix session"),
        header.id,
        cbmix_core::util::iso_utc(header.created_at),
        header.cwd.as_deref().unwrap_or("-"),
        header.provider.as_deref().unwrap_or("-"),
        header.model.as_deref().unwrap_or("-"),
    ));
    for ev in events {
        match ev.kind.as_str() {
            "user" => {
                out.push_str(&format!("## User\n\n{}\n\n", ev.text.as_deref().unwrap_or("")));
                if let Some(atts) = &ev.attachments {
                    for a in atts {
                        out.push_str(&format!("- attachment: {} ({})\n", a.name, a.mime));
                    }
                    out.push('\n');
                }
            }
            "assistant" => out.push_str(&format!("## Assistant\n\n{}\n\n", ev.text.as_deref().unwrap_or(""))),
            "reasoning" => out.push_str(&format!("<details><summary>Reasoning</summary>\n\n{}\n\n</details>\n\n", ev.text.as_deref().unwrap_or(""))),
            "tool_call" => out.push_str(&format!("> **tool {}** `{}`\n>\n> ```json\n> {}\n> ```\n\n", ev.name.as_deref().unwrap_or(""), ev.call_id.as_deref().unwrap_or(""), ev.args.as_deref().unwrap_or("{}"))),
            "tool_result" => out.push_str(&format!("> **result** ({}): {}\n\n", if ev.ok.unwrap_or(false) { "ok" } else { "error" }, ev.output.as_deref().unwrap_or("").lines().take(12).collect::<Vec<_>>().join("\n> "))),
            "todo" => {
                if let Some(items) = &ev.items {
                    out.push_str("### Todos\n\n");
                    for t in items {
                        out.push_str(&format!("- [{}] {}\n", t.status, t.content));
                    }
                    out.push('\n');
                }
            }
            "error" => out.push_str(&format!("**Error:** {}\n\n", ev.text.as_deref().unwrap_or(""))),
            _ => {}
        }
    }
    out
}

/* ---------------------------- files & terminal ---------------------------- */

pub async fn list_files(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult {
    let workspace = file_root(&state, &q);
    let rel = q.get("path").map(|s| s.as_str()).unwrap_or("");
    let target = if rel.is_empty() {
        workspace.clone()
    } else {
        cbmix_core::util::path_within(&workspace, std::path::Path::new(rel))
            .ok_or_else(|| err_json(StatusCode::FORBIDDEN, "path outside workspace"))?
    };
    let mut entries = Vec::new();
    let rd = std::fs::read_dir(&target).map_err(|e| err_json(StatusCode::BAD_REQUEST, format!("cannot list: {}", e)))?;
    for entry in rd.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') && name != ".env" {
            continue;
        }
        let meta = entry.metadata().ok();
        entries.push(json!({
            "name": name,
            "type": if meta.as_ref().map(|m| m.is_dir()).unwrap_or(false) { "dir" } else { "file" },
            "size": meta.as_ref().map(|m| m.len()).unwrap_or(0),
        }));
    }
    entries.sort_by(|a, b| {
        let ta = a["type"].as_str() == Some("dir");
        let tb = b["type"].as_str() == Some("dir");
        tb.cmp(&ta).then(a["name"].as_str().cmp(&b["name"].as_str()))
    });
    Ok(ok_json(json!({"path": rel, "entries": entries})))
}

pub async fn read_file(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult {
    let workspace = file_root(&state, &q);
    let rel = q.get("path").cloned().unwrap_or_default();
    let target = cbmix_core::util::path_within(&workspace, std::path::Path::new(&rel))
        .ok_or_else(|| err_json(StatusCode::FORBIDDEN, "path outside workspace"))?;
    let bytes = std::fs::read(&target).map_err(|e| err_json(StatusCode::NOT_FOUND, format!("cannot read: {}", e)))?;
    if cbmix_core::tools::base64_encode(&bytes[..bytes.len().min(16)]).is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "empty file"));
    }
    if bytes.len() > 512_000 {
        return Err(err_json(StatusCode::BAD_REQUEST, "file too large for preview (>500KB)"));
    }
    let binary = bytes.iter().filter(|&&b| b == 0).count() > 0
        || bytes
            .iter()
            .filter(|&&b| b < 9 || (b > 13 && b < 32))
            .count()
            * 20
            > bytes.len().max(1);
    if binary {
        return Ok(ok_json(json!({"path": rel, "binary": true, "size": bytes.len()})));
    }
    Ok(ok_json(json!({
        "path": rel,
        "binary": false,
        "content": String::from_utf8_lossy(&bytes),
    })))
}

pub async fn terminal(State(state): State<Arc<AppState>>, Json(body): Json<Value>) -> ApiResult {
    let command = body.get("command").and_then(|c| c.as_str()).unwrap_or("").to_string();
    if command.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "command is required"));
    }
    let root = body.get("root").and_then(|r| r.as_str()).map(std::path::PathBuf::from);
    let workspace = match root {
        Some(p) if p.is_dir() => p,
        _ => session_workspace(&state),
    };
    let program = if cfg!(windows) { "powershell" } else { "sh" };
    let flag = if cfg!(windows) { "-Command" } else { "-c" };
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        tokio::process::Command::new(program)
            .arg(flag)
            .arg(&command)
            .current_dir(&workspace)
            .output(),
    )
    .await;
    match out {
        Err(_) => Err(err_json(StatusCode::GATEWAY_TIMEOUT, "command timed out")),
        Ok(Err(e)) => Err(err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("spawn failed: {}", e))),
        Ok(Ok(output)) => Ok(ok_json(json!({
            "exit_code": output.status.code().unwrap_or(-1),
            "stdout": String::from_utf8_lossy(&output.stdout),
            "stderr": String::from_utf8_lossy(&output.stderr),
        }))),
    }
}

fn session_workspace(state: &Arc<AppState>) -> std::path::PathBuf {
    state
        .settings
        .load()
        .default_workspace
        .into_option()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// Files/terminal operate on the session workspace when the client passes
/// `root` (an absolute dir); otherwise the configured default workspace.
fn file_root(state: &Arc<AppState>, q: &HashMap<String, String>) -> std::path::PathBuf {
    if let Some(root) = q.get("root") {
        let p = std::path::PathBuf::from(root);
        if p.is_dir() {
            return p;
        }
    }
    session_workspace(state)
}

/* ------------------------------ attachments ------------------------------- */

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> ApiResult {
    let name = q.get("name").cloned().unwrap_or_else(|| "file.bin".into());
    let mime = guess_mime(&name);
    let id = cbmix_core::util::new_id("att");
    let dir = cbmix_core::util::attachments_dir().join(&id);
    std::fs::create_dir_all(&dir).map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("save failed: {}", e)))?;
    let safe_name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let path = dir.join(&safe_name);
    std::fs::write(&path, &body).map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("save failed: {}", e)))?;

    let is_image = mime.starts_with("image/");
    let data_url = if is_image && body.len() <= 4_500_000 {
        Some(format!("data:{};base64,{}", mime, cbmix_core::tools::base64_encode(&body)))
    } else {
        None
    };
    let text_preview = if mime == "text/plain" || safe_name.ends_with(".md") || safe_name.ends_with(".txt") || safe_name.ends_with(".json") {
        let s = String::from_utf8_lossy(&body).to_string();
        Some(s.chars().take(60_000).collect())
    } else {
        None
    };
    let att = Attachment {
        id: id.clone(),
        name: name.clone(),
        mime: mime.to_string(),
        size: body.len() as u64,
        data_url,
        path: Some(path.display().to_string()),
        text_preview,
    };
    state.attachments.lock().unwrap().insert(id.clone(), att.clone());
    Ok(ok_json(serde_json::to_value(&att).unwrap_or(json!({}))))
}

pub async fn attachment_bytes(
    State(_state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let dir = cbmix_core::util::attachments_dir().join(&id);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return err_json(StatusCode::NOT_FOUND, "attachment not found");
    };
    for entry in rd.filter_map(|e| e.ok()) {
        if let Ok(bytes) = std::fs::read(entry.path()) {
            let mime = guess_mime(&entry.file_name().to_string_lossy());
            return (
                [(axum::http::header::CONTENT_TYPE, mime)],
                bytes,
            )
                .into_response();
        }
    }
    err_json(StatusCode::NOT_FOUND, "attachment not found")
}

fn guess_mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "md" | "txt" | "log" | "csv" => "text/plain",
        _ => "application/octet-stream",
    }
}

/* -------------------------------- skills ---------------------------------- */

pub async fn list_skills() -> Response {
    let skills: Vec<Value> = cbmix_core::skills::list()
        .into_iter()
        .map(|s| json!({"name": s.name, "description": s.description, "source": s.source}))
        .collect();
    ok_json(json!({"skills": skills}))
}

/* ----------------------------- mozhi packages ----------------------------- */

/// Red/white/black theme tokens served from the real cbmix-ui Mozhi package
/// (executed in the interpreter; built-in fallback when absent).
pub async fn ui_theme_tokens() -> Response {
    let tokens = crate::pkgserve::ui_tokens().await;
    let mut v: Value = serde_json::from_str(&tokens).unwrap_or(json!({}));
    if v.is_null() {
        v = json!({"meta": {"palette": "red-white-black", "source": "fallback"}});
    }
    ok_json(v)
}

/* -------------------------------- connect --------------------------------- */

pub async fn connect(State(state): State<Arc<AppState>>, Json(body): Json<Value>) -> ApiResult {
    let Some(token) = &state.token else {
        return Ok(ok_json(json!({"ok": true, "auth": false})));
    };
    let supplied = body.get("token").and_then(|t| t.as_str()).unwrap_or("");
    if supplied == token {
        Ok(ok_json(json!({"ok": true, "auth": true})))
    } else {
        Err(err_json(StatusCode::UNAUTHORIZED, "bad launch token"))
    }
}
