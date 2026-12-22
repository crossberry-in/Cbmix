//! The agent turn loop: prompt → provider stream → tool calls → results →
//! repeat, with approval gating, todos, plan mode, questions, subagents,
//! usage tracking and streaming deltas fanned out to SSE subscribers.

use crate::providers::{stream_call, CallRequest, Msg, Part, StreamEvent, ToolDef, ToolCallItem};
use crate::session::{Attachment, Event, SessionHeader, SessionStore};
use crate::settings::{AppSettings, CredentialStore, SettingsStore};
use crate::tools::{self, ToolCtx};
use crate::util::{estimate_tokens, now_ms};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, oneshot};

pub struct AgentState {
    pub store: Arc<SessionStore>,
    pub settings: Arc<SettingsStore>,
    pub credentials: Arc<CredentialStore>,
    pub client: reqwest::Client,
    channels: Mutex<HashMap<String, broadcast::Sender<Event>>>,
    approvals: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    questions: Mutex<HashMap<String, oneshot::Sender<String>>>,
    plans: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    stops: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

pub struct TurnOutput {
    pub text: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub duration_ms: u64,
}

impl AgentState {
    pub fn new(store: Arc<SessionStore>, settings: Arc<SettingsStore>, credentials: Arc<CredentialStore>) -> Self {
        AgentState {
            store,
            settings,
            credentials,
            client: reqwest::Client::builder()
                .user_agent("cbmix/1.0 (+https://github.com/crossberry-in/Cbmix)")
                .connect_timeout(std::time::Duration::from_secs(20))
                .build()
                .unwrap_or_default(),
            channels: Mutex::new(HashMap::new()),
            approvals: Mutex::new(HashMap::new()),
            questions: Mutex::new(HashMap::new()),
            plans: Mutex::new(HashMap::new()),
            stops: Mutex::new(HashMap::new()),
        }
    }

    /* --------------------------- pub/sub plumbing -------------------------- */

    pub fn subscribe(&self, session_id: &str) -> broadcast::Receiver<Event> {
        let mut channels = self.channels.lock().unwrap();
        let tx = channels
            .entry(session_id.to_string())
            .or_insert_with(|| broadcast::channel(512).0);
        tx.subscribe()
    }

    pub fn push(&self, session_id: &str, ev: Event) {
        let channels = self.channels.lock().unwrap();
        if let Some(tx) = channels.get(session_id) {
            let _ = tx.send(ev); // lagging UIs drop deltas; fine
        }
    }

    pub fn stop(&self, session_id: &str) {
        let stops = self.stops.lock().unwrap();
        if let Some(flag) = stops.get(session_id) {
            flag.store(true, Ordering::SeqCst);
        }
        drop(stops);
        // release any pending waits so the turn can unwind
        {
            let mut approvals = self.approvals.lock().unwrap();
            for (_, tx) in approvals.drain() {
                let _ = tx.send(false);
            }
        }
        {
            let mut plans = self.plans.lock().unwrap();
            for (_, tx) in plans.drain() {
                let _ = tx.send(false);
            }
        }
        {
            let mut questions = self.questions.lock().unwrap();
            for (_, tx) in questions.drain() {
                let _ = tx.send("__stopped__".into());
            }
        }
    }

    pub fn approve(&self, call_id: &str, ok: bool) {
        if let Some(tx) = self.approvals.lock().unwrap().remove(call_id) {
            let _ = tx.send(ok);
        }
    }

    pub fn answer(&self, question_id: &str, answer: &str) {
        if let Some(tx) = self.questions.lock().unwrap().remove(question_id) {
            let _ = tx.send(answer.to_string());
        }
    }

    pub fn decide_plan(&self, session_id: &str, ok: bool) {
        if let Some(tx) = self.plans.lock().unwrap().remove(session_id) {
            let _ = tx.send(ok);
        }
    }

    fn stop_flag(&self, session_id: &str) -> Arc<AtomicBool> {
        let mut stops = self.stops.lock().unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        stops.insert(session_id.to_string(), flag.clone());
        flag
    }

    /* ------------------------------ resolution ----------------------------- */

    fn resolve_model(&self, header: &SessionHeader, settings: &AppSettings) -> Result<(crate::catalog::ProviderSpec, String, String /*api key*/, String /*base url*/), String> {
        let (provider_id, model) = {
            match (&header.provider, &header.model) {
                (Some(p), Some(m)) if !p.is_empty() && !m.is_empty() => (p.clone(), m.clone()),
                _ => {
                    let dm = &settings.default_model;
                    if dm.provider.is_empty() || dm.model.is_empty() {
                        return Err("No model configured. Open Settings → Models to connect a provider (signup or API key), then pick a default model.".into());
                    }
                    (dm.provider.clone(), dm.model.clone())
                }
            }
        };
        let spec = crate::catalog::find(&provider_id)
            .ok_or_else(|| format!("Unknown provider '{}'", provider_id))?
            .clone();
        let stored = self.credentials.get(&provider_id);
        let api_key = match &stored {
            Some(e) if !e.api_key.trim().is_empty() => e.api_key.clone(),
            _ => std::env::var(&spec.env_key).unwrap_or_default(),
        };
        let base_url = stored
            .and_then(|e| e.base_url.clone())
            .filter(|b| !b.trim().is_empty())
            .unwrap_or_else(|| spec.base_url.to_string());
        Ok((spec, model, api_key, base_url))
    }

    /* ------------------------------ turn loop ------------------------------ */

    pub fn run_turn(
        &self,
        session_id: &str,
        user_text: &str,
        attachments: Vec<Attachment>,
        depth: u32,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<TurnOutput, String>> + Send + '_>> {
        let session_id = session_id.to_string();
        let user_text = user_text.to_string();
        Box::pin(async move {
            self.run_turn_inner(&session_id, &user_text, attachments, depth).await
        })
    }

    async fn run_turn_inner(
        &self,
        session_id: &str,
        user_text: &str,
        attachments: Vec<Attachment>,
        depth: u32,
    ) -> Result<TurnOutput, String> {
        let start = now_ms();
        let settings = self.settings.load();
        let stop_flag = self.stop_flag(session_id);
        let stopped = || stop_flag.load(Ordering::SeqCst);

        let loaded = self.store.load(session_id).map_err(|e| e.to_string())?;
        let workspace: PathBuf = loaded
            .header
            .cwd
            .clone()
            .filter(|c| !c.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        if !workspace.exists() {
            let _ = std::fs::create_dir_all(&workspace);
        }

        // persist user event
        let mut user_ev = Event::new("user");
        user_ev.text = Some(user_text.to_string());
        if !attachments.is_empty() {
            user_ev.attachments = Some(attachments.clone());
        }
        self.store.append(session_id, &user_ev).map_err(|e| e.to_string())?;
        self.push(session_id, user_ev.clone());

        self.status(session_id, "running");

        // provider/model
        let (spec, model, api_key, base_url) = self.resolve_model(&loaded.header, &settings)?;

        // record model on first use
        if loaded.header.provider.is_none() {
            let sid = session_id.to_string();
            let _ = self.store.update_header(&sid, |h| {
                h.provider = Some(spec.id.to_string());
                h.model = Some(model.clone());
            });
        }

        // mozhi availability flag once
        let mozhi_ok = settings.mozhi_enabled && crate::mozhi::is_available();

        let tool_defs = tools::tool_defs(settings.plan_mode, mozhi_ok, settings.web_search_enabled);
        let defs_wire: Vec<ToolDef> = tool_defs
            .iter()
            .map(|t| ToolDef {
                name: t.name.to_string(),
                description: t.description.clone(),
                parameters: t.parameters.clone(),
            })
            .collect();

        let mut history = build_history(&loaded.events, &user_ev, &attachments);
        let system = system_prompt(&workspace, &settings, depth);

        let mut final_text = String::new();
        let mut total_in = 0u64;
        let mut total_out = 0u64;
        let max_iters = settings.max_tool_iterations.max(1) as usize;
        let mut iter = 0usize;

        while iter < max_iters {
            iter += 1;
            if stopped() {
                self.push(session_id, note_event("stopped", "Turn stopped by user"));
                break;
            }

            let req = CallRequest {
                provider: spec.clone(),
                api_key: api_key.clone(),
                base_url: base_url.clone(),
                model: model.clone(),
                messages: {
                    let mut m = vec![Msg::system(&system)];
                    m.extend(cap_context(history.clone(), settings.context_cap_messages as usize));
                    m
                },
                tools: defs_wire.clone(),
                max_tokens: 16384,
                temperature: None,
            };

            // stream
            let (tx, mut rx) = mpsc_channel();
            let client = self.client.clone();
            let sid = session_id.to_string();
            let handle = tokio::spawn(async move {
                stream_call(&client, req, tx).await
            });

            #[allow(unused_assignments)]
            let mut result: Option<crate::providers::StreamResult> = None;
            while let Some(ev) = rx.recv().await {
                match ev {
                    StreamEvent::TextDelta(s) => {
                        self.push(session_id, delta_event("delta", &s));
                    }
                    StreamEvent::ReasoningDelta(s) => {
                        if settings.stream_reasoning {
                            self.push(session_id, delta_event("reasoning_delta", &s));
                        }
                    }
                    StreamEvent::ToolCallStart { call_id, name } => {
                        let mut ev = Event::new("status");
                        ev.state = Some(format!("tool:{}", name));
                        self.push(session_id, ev);
                        let _ = call_id;
                    }
                    StreamEvent::ToolCallArgsDelta { .. } => {}
                    StreamEvent::ToolCallsFinished(_) => {}
                    StreamEvent::Usage { input, output } => {
                        total_in += input;
                        total_out += output;
                    }
                    StreamEvent::Done { .. } => {}
                }
                let _ = &sid;
            }
            match handle.await {
                Ok(Ok(r)) => result = Some(r),
                Ok(Err(e)) => {
                    self.persist_error(session_id, &e);
                    self.status(session_id, "error");
                    return Err(e);
                }
                Err(e) => {
                    let msg = format!("agent task panicked: {}", e);
                    self.persist_error(session_id, &msg);
                    self.status(session_id, "error");
                    return Err(msg);
                }
            }
            let result = result.ok_or_else(|| "provider stream ended without a result".to_string())?;

            // persist assistant text/reasoning
            if !result.text.is_empty() {
                let mut ev = Event::new("assistant");
                ev.text = Some(result.text.clone());
                self.store.append(session_id, &ev).map_err(|e| e.to_string())?;
                self.push(session_id, ev.clone());
                history.push(Msg::assistant(&result.text));
            }
            if !result.reasoning.is_empty() && settings.stream_reasoning {
                let mut ev = Event::new("reasoning");
                ev.text = Some(result.reasoning.clone());
                self.store.append(session_id, &ev).map_err(|e| e.to_string())?;
                self.push(session_id, ev.clone());
            }

            if result.tool_calls.is_empty() {
                final_text = result.text;
                break;
            }
            final_text = result.text.clone();

            // attach tool_calls to the pending assistant message for context
            {
                let mut am = Msg { role: "assistant".into(), parts: vec![], tool_calls: vec![], tool_call_id: None, name: None };
                am.tool_calls = result.tool_calls.clone();
                if result.text.is_empty() {
                    history.pop(); // we pushed an empty assistant; replace with the tool_call one
                }
                history.push(am);
            }

            for call in &result.tool_calls {
                if stopped() {
                    self.push(session_id, note_event("stopped", "Turn stopped by user"));
                    break;
                }
                let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or(serde_json::json!({}));

                // persist tool_call
                let mut ev = Event::new("tool_call");
                ev.call_id = Some(call.id.clone());
                ev.name = Some(call.name.clone());
                ev.args = Some(call.arguments.clone());
                self.store.append(session_id, &ev).map_err(|e| e.to_string())?;
                self.push(session_id, ev.clone());

                // approval gate
                let spec_meta = tool_defs.iter().find(|t| t.name == call.name);
                let mutating = spec_meta.map(|t| t.mutating).unwrap_or(false);
                let preset = settings.permission_preset.as_str();
                let needs_approval = match preset {
                    "danger_full_access" => false,
                    "auto" => false, // auto approves workspace-scope actions; the shell tool confines to cwd
                    "workspace_write" => mutating && call.name != "bash" && call.name != "pwsh",
                    "read_only" => mutating,
                    _ => false,
                };
                if needs_approval {
                    let mut aev = Event::new("approval_request");
                    aev.call_id = Some(call.id.clone());
                    aev.name = Some(call.name.clone());
                    aev.args = Some(call.arguments.clone());
                    self.store.append(session_id, &aev).map_err(|e| e.to_string())?;
                    self.push(session_id, aev.clone());
                    let (otx, orx) = oneshot::channel();
                    self.approvals.lock().unwrap().insert(call.id.clone(), otx);
                    let approved = match orx.await {
                        Ok(v) => v,
                        Err(_) => false,
                    };
                    let mut rev = Event::new("approval_response");
                    rev.call_id = Some(call.id.clone());
                    rev.approved = Some(approved);
                    self.store.append(session_id, &rev).map_err(|e| e.to_string())?;
                    self.push(session_id, rev.clone());
                    if !approved {
                        let denied = "User declined this tool call. Ask how to proceed or adjust the plan.".to_string();
                        self.record_tool_result(session_id, &call.id, &call.name, false, &denied, 0, &mut history).await?;
                        continue;
                    }
                }

                self.status(session_id, &format!("tool:{}", call.name));
                let t0 = now_ms();
                let ctx = ToolCtx {
                    workspace: workspace.clone(),
                    client: &self.client,
                    web_search_enabled: settings.web_search_enabled,
                };

                let outcome = if call.name == "subagent" {
                    if depth > 0 {
                        tools::plain(false, "Nested subagents are not allowed (depth limit).")
                    } else {
                        let task = args.get("task").and_then(|t| t.as_str()).unwrap_or("").to_string();
                        if task.trim().is_empty() {
                            tools::plain(false, "task is required")
                        } else {
                            match self.spawn_subagent(session_id, &task, args.get("label").and_then(|l| l.as_str()).unwrap_or("subagent"), &settings).await {
                                Ok(text) => tools::plain(true, &text),
                                Err(e) => tools::plain(false, &format!("subagent failed: {}", e)),
                            }
                        }
                    }
                } else if call.name == "list_sessions" {
                    let mut lines = Vec::new();
                    if let Ok(list) = self.store.list(false) {
                        for h in list.iter().take(20) {
                            lines.push(format!(
                                "{}  {}  ({})",
                                h.id,
                                h.title.as_deref().unwrap_or("(untitled)"),
                                crate::util::iso_utc(h.updated_at)
                            ));
                        }
                    }
                    tools::plain(true, &lines.join("\n"))
                } else {
                    tools::execute(&call.name, &args, &ctx).await
                };
                let duration = (now_ms() - t0) as u64;

                // side effects
                if let Some(items) = &outcome.todos {
                    let mut tev = Event::new("todo");
                    tev.items = Some(items.clone());
                    self.store.append(session_id, &tev).map_err(|e| e.to_string())?;
                    self.push(session_id, tev.clone());
                }
                if let Some((files, note)) = &outcome.deliverables {
                    let mut dev = Event::new("deliverable");
                    dev.files = Some(files.clone());
                    dev.note = Some(note.clone());
                    self.store.append(session_id, &dev).map_err(|e| e.to_string())?;
                    self.push(session_id, dev.clone());
                }

                if let Some(plan) = &outcome.plan {
                    // plan mode: ask the user to approve
                    let mut pev = Event::new("plan");
                    pev.text = Some(plan.clone());
                    self.store.append(session_id, &pev).map_err(|e| e.to_string())?;
                    self.push(session_id, pev.clone());
                    let (otx, orx) = oneshot::channel();
                    self.plans.lock().unwrap().insert(session_id.to_string(), otx);
                    self.status(session_id, "plan_review");
                    let approved = orx.await.unwrap_or(false);
                    let mut dec = Event::new("plan_decision");
                    dec.approved = Some(approved);
                    self.store.append(session_id, &dec).map_err(|e| e.to_string())?;
                    self.push(session_id, dec.clone());
                    if !approved {
                        let msg = "User rejected the plan. Do not proceed; ask what to change.".to_string();
                        self.record_tool_result(session_id, &call.id, &call.name, false, &msg, duration, &mut history).await?;
                        continue;
                    }
                    self.record_tool_result(session_id, &call.id, &call.name, true, "Plan approved — proceed with implementation using all tools.", duration, &mut history).await?;
                    continue;
                }

                if let Some((question, options)) = &outcome.question {
                    let qid = call.id.clone();
                    let mut qev = Event::new("question");
                    qev.call_id = Some(qid.clone());
                    qev.question = Some(question.clone());
                    qev.options = Some(options.clone());
                    self.store.append(session_id, &qev).map_err(|e| e.to_string())?;
                    self.push(session_id, qev.clone());
                    let (otx, orx) = oneshot::channel();
                    self.questions.lock().unwrap().insert(qid.clone(), otx);
                    self.status(session_id, "awaiting_user");
                    let answer = orx.await.unwrap_or_else(|_| "__stopped__".into());
                    let mut aev = Event::new("answer");
                    aev.call_id = Some(qid.clone());
                    aev.answer = Some(answer.clone());
                    self.store.append(session_id, &aev).map_err(|e| e.to_string())?;
                    self.push(session_id, aev.clone());
                    let text = if answer == "__stopped__" { "User stopped before answering." } else { &answer };
                    self.record_tool_result(session_id, &call.id, &call.name, answer != "__stopped__", text, duration, &mut history).await?;
                    continue;
                }

                // images (read_image) become tool message + synthetic user image parts
                self.record_tool_result_full(session_id, &call.id, &call.name, outcome.ok, &outcome.output, &outcome.images, duration, &mut history).await?;
            }

            self.status(session_id, "running");
        }

        // usage + auto title
        if total_in == 0 && !final_text.is_empty() {
            // estimate when the provider did not report usage
            let chars: usize = history.iter().map(|m| m.text().chars().count()).sum();
            total_in = estimate_tokens(&" ".repeat(chars.min(2_000_000)));
            total_out = estimate_tokens(&final_text);
        }
        let mut uev = Event::new("usage");
        uev.input_tokens = Some(total_in);
        uev.output_tokens = Some(total_out);
        uev.duration_ms = Some((now_ms() - start) as u64);
        self.store.append(session_id, &uev).map_err(|e| e.to_string())?;
        self.push(session_id, uev.clone());

        // auto-title on first exchange
        let should_title = self.store.load(session_id).map(|l| l.header.auto_title).unwrap_or(false);
        if should_title {
            let title: String = user_text
                .lines()
                .next()
                .unwrap_or("New session")
                .chars()
                .take(60)
                .collect();
            let sid = session_id.to_string();
            let mut tev = Event::new("title");
            tev.title = Some(title.clone());
            let _ = self.store.append(session_id, &tev);
            self.push(session_id, tev);
            let _ = self.store.update_header(&sid, |h| {
                h.title = Some(title);
                h.auto_title = false;
                h.unread = false;
            });
        }

        self.status(session_id, "idle");
        self.stops.lock().unwrap().remove(session_id);

        Ok(TurnOutput {
            text: final_text,
            input_tokens: total_in,
            output_tokens: total_out,
            duration_ms: (now_ms() - start) as u64,
        })
    }

    async fn record_tool_result(
        &self,
        session_id: &str,
        call_id: &str,
        name: &str,
        ok: bool,
        output: &str,
        duration_ms: u64,
        history: &mut Vec<Msg>,
    ) -> Result<(), String> {
        self.record_tool_result_full(session_id, call_id, name, ok, output, &[], duration_ms, history).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_tool_result_full(
        &self,
        session_id: &str,
        call_id: &str,
        name: &str,
        ok: bool,
        output: &str,
        images: &[String],
        duration_ms: u64,
        history: &mut Vec<Msg>,
    ) -> Result<(), String> {
        let mut ev = Event::new("tool_result");
        ev.call_id = Some(call_id.to_string());
        ev.name = Some(name.to_string());
        ev.ok = Some(ok);
        ev.output = Some(output.to_string());
        ev.duration_ms = Some(duration_ms);
        self.store.append(session_id, &ev).map_err(|e| e.to_string())?;
        self.push(session_id, ev.clone());
        history.push(Msg::tool_result(call_id, name, output));
        // images go back as a user message right after the tool result
        if !images.is_empty() {
            let parts: Vec<Part> = images
                .iter()
                .map(|u| Part::Image { data_url: u.clone() })
                .chain(std::iter::once(Part::Text("[image attached from read_image]".into())))
                .collect();
            history.push(Msg::user_parts(parts));
        }
        Ok(())
    }

    fn persist_error(&self, session_id: &str, msg: &str) {
        let mut ev = Event::new("error");
        ev.text = Some(msg.to_string());
        let _ = self.store.append(session_id, &ev);
        self.push(session_id, ev);
    }

    fn status(&self, session_id: &str, state: &str) {
        let mut ev = Event::new("status");
        ev.state = Some(state.to_string());
        self.push(session_id, ev);
    }

    async fn spawn_subagent(
        &self,
        parent_id: &str,
        task: &str,
        label: &str,
        settings: &AppSettings,
    ) -> Result<String, String> {
        let parent = self.store.load(parent_id).map_err(|e| e.to_string())?;
        let header = self
            .store
            .create(parent.header.cwd.as_deref(), "subagent", Some(parent_id))
            .map_err(|e| e.to_string())?;
        let _ = self.store.update_header(&header.id, |h| h.title = Some(format!("{} (subagent)", label)));
        // strip the subagent tool for the child by running at depth 1
        let out = self
            .run_turn(&header.id, task, vec![], 1)
            .await
            .map_err(|e| format!("subagent turn failed: {}", e))?;
        let _ = settings;
        Ok(format!(
            "[subagent {} finished]\n{}",
            label,
            if out.text.trim().is_empty() { "(no final text)" } else { out.text.trim() }
        ))
    }
}

/* ------------------------------ helpers ---------------------------------- */

fn mpsc_channel() -> (tokio::sync::mpsc::Sender<StreamEvent>, tokio::sync::mpsc::Receiver<StreamEvent>) {
    tokio::sync::mpsc::channel(256)
}

fn delta_event(kind: &str, text: &str) -> Event {
    let mut ev = Event::new(kind);
    ev.text = Some(text.to_string());
    ev
}

fn note_event(kind: &str, text: &str) -> Event {
    let mut ev = Event::new(kind);
    ev.text = Some(text.to_string());
    ev
}

/// Build provider messages from persisted events plus the new user turn.
fn build_history(events: &[Event], new_user: &Event, attachments: &[Attachment]) -> Vec<Msg> {
    let mut out: Vec<Msg> = Vec::new();
    let mut pending_assistant: Option<Msg> = None;
    let mut saw_new_user = false;

    let flush_assistant = |out: &mut Vec<Msg>, pending: &mut Option<Msg>| {
        if let Some(m) = pending.take() {
            out.push(m);
        }
    };

    for ev in events {
        match ev.kind.as_str() {
            "user" => {
                flush_assistant(&mut out, &mut pending_assistant);
                if ev.id == new_user.id {
                    saw_new_user = true;
                }
                let mut parts: Vec<Part> = vec![];
                if let Some(t) = &ev.text {
                    parts.push(Part::Text(t.clone()));
                }
                if let Some(atts) = &ev.attachments {
                    for att in atts {
                        parts.extend(tools::attachment_parts(att));
                    }
                }
                if parts.is_empty() {
                    parts.push(Part::Text(String::new()));
                }
                out.push(Msg::user_parts(parts));
            }
            "assistant" => {
                flush_assistant(&mut out, &mut pending_assistant);
                let text = ev.text.clone().unwrap_or_default();
                pending_assistant = Some(Msg::assistant(&text));
            }
            "tool_call" => {
                let call = ToolCallItem {
                    id: ev.call_id.clone().unwrap_or_default(),
                    name: ev.name.clone().unwrap_or_default(),
                    arguments: ev.args.clone().unwrap_or_else(|| "{}".into()),
                };
                let m = pending_assistant.get_or_insert_with(|| Msg {
                    role: "assistant".into(),
                    parts: vec![],
                    tool_calls: vec![],
                    tool_call_id: None,
                    name: None,
                });
                m.tool_calls.push(call);
            }
            "tool_result" => {
                flush_assistant(&mut out, &mut pending_assistant);
                out.push(Msg::tool_result(
                    &ev.call_id.clone().unwrap_or_default(),
                    ev.name.clone().unwrap_or_else(|| "tool".to_string()).as_str(),
                    &ev.output.clone().unwrap_or_default(),
                ));
            }
            "error" => {
                flush_assistant(&mut out, &mut pending_assistant);
                out.push(Msg::user(&format!(
                    "[system error] {}",
                    ev.text.clone().unwrap_or_default()
                )));
            }
            _ => {}
        }
    }
    flush_assistant(&mut out, &mut pending_assistant);
    if !saw_new_user {
        // the new turn is not yet in `events` (events were read before it
        // was persisted) — append it explicitly
        let mut parts: Vec<Part> = vec![];
        if let Some(t) = &new_user.text {
            parts.push(Part::Text(t.clone()));
        }
        for att in attachments {
            parts.extend(tools::attachment_parts(att));
        }
        if parts.is_empty() {
            parts.push(Part::Text(String::new()));
        }
        out.push(Msg::user_parts(parts));
    }
    out
}

/// Keep the last N messages, but always keep the leading system message.
fn cap_context(history: Vec<Msg>, cap: usize) -> Vec<Msg> {
    if cap == 0 || history.len() <= cap {
        return history;
    }
    history[history.len() - cap..].to_vec()
}

fn system_prompt(workspace: &std::path::Path, settings: &AppSettings, depth: u32) -> String {
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
    let mozhi_line = if settings.mozhi_enabled && crate::mozhi::is_available() {
        "Mozhi scripting is available: use `mozhi_run` for automation snippets (skills live in ~/.cbmix/skills and the bundled library)."
    } else {
        "Mozhi scripting is configured but the interpreter was not found; do not call mozhi_run."
    };
    let plan_line = if settings.plan_mode {
        "PLAN MODE: study the task, then submit a plan with the `plan` tool and wait for approval before touching files."
    } else {
        ""
    };
    let sub_line = if depth > 0 {
        "You are running as a subagent: complete your task and finish with a concise final answer."
    } else {
        "You may delegate self-contained subtasks with `subagent`."
    };
    format!(
        "You are Cbmix, an AI agent workspace running on the user's machine.\n\
         Workspace: {cwd}\nOS: {os}  Date: {date}\n\n\
         Core rules:\n\
         - Work directly: read files before editing them, prefer small verifiable steps, and verify changes (build/test) when you can.\n\
         - Use `todo_write` for multi-step work and keep exactly one item in_progress.\n\
         - Shell commands run inside the workspace; do not wander outside it without telling the user.\n\
         - When you produce files the user should review, finish with `present` listing them.\n\
         - Be concise in prose; put substance in code and diffs.\n\
         - If a request is ambiguous in a way that changes the outcome, ask with `ask_user_question`.\n\
         {mozhi}\n{plan}\n{sub}",
        cwd = workspace.display(),
        os = os,
        date = crate::util::iso_utc(now_ms()),
        mozhi = mozhi_line,
        plan = plan_line,
        sub = sub_line,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_from_events() {
        let mut u = Event::new("user");
        u.text = Some("do it".into());
        let mut a = Event::new("assistant");
        a.text = Some("on it".into());
        let mut c = Event::new("tool_call");
        c.call_id = Some("c1".into());
        c.name = Some("read".into());
        c.args = Some("{\"path\":\"x\"}".into());
        let mut r = Event::new("tool_result");
        r.call_id = Some("c1".into());
        r.name = Some("read".into());
        r.output = Some("file body".into());
        let events = vec![u, a, c, r];
        let mut nu = Event::new("user");
        nu.text = Some("next".into());
        let hist = build_history(&events, &nu, &[]);
        assert_eq!(hist.len(), 4);
        assert_eq!(hist[0].role, "user");
        assert_eq!(hist[1].role, "assistant");
        assert_eq!(hist[1].tool_calls.len(), 1);
        assert_eq!(hist[2].role, "tool");
        assert_eq!(hist[3].text(), "next");
    }

    #[test]
    fn cap_context_keeps_tail() {
        let h: Vec<Msg> = (0..10).map(|i| Msg::user(&i.to_string())).collect();
        let capped = cap_context(h, 4);
        assert_eq!(capped.len(), 4);
        assert_eq!(capped[0].text(), "6");
    }
}
