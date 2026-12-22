//! Streaming LLM adapters. Three wire protocols cover the whole catalog:
//! `openai-completions`, `anthropic-messages`, `google-generative-ai`.
//! Every adapter turns a provider-neutral `CallRequest` into a stream of
//! provider-neutral `StreamEvent`s (text / reasoning / tool calls / usage).

use crate::catalog::{Protocol, ProviderSpec};
use crate::util::new_id;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub enum Part {
    Text(String),
    Image { data_url: String },
}

#[derive(Debug, Clone)]
pub struct ToolCallItem {
    pub id: String,
    pub name: String,
    pub arguments: String, // JSON text
}

#[derive(Debug, Clone)]
pub struct Msg {
    pub role: String, // system | user | assistant | tool
    pub parts: Vec<Part>,
    pub tool_calls: Vec<ToolCallItem>,
    pub tool_call_id: Option<String>,
    pub name: Option<String>,
}

impl Msg {
    pub fn system(text: &str) -> Self {
        Msg { role: "system".into(), parts: vec![Part::Text(text.to_string())], tool_calls: vec![], tool_call_id: None, name: None }
    }
    pub fn user(text: &str) -> Self {
        Msg { role: "user".into(), parts: vec![Part::Text(text.to_string())], tool_calls: vec![], tool_call_id: None, name: None }
    }
    pub fn user_parts(parts: Vec<Part>) -> Self {
        Msg { role: "user".into(), parts, tool_calls: vec![], tool_call_id: None, name: None }
    }
    pub fn assistant(text: &str) -> Self {
        Msg { role: "assistant".into(), parts: vec![Part::Text(text.to_string())], tool_calls: vec![], tool_call_id: None, name: None }
    }
    pub fn tool_result(call_id: &str, name: &str, text: &str) -> Self {
        Msg { role: "tool".into(), parts: vec![Part::Text(text.to_string())], tool_calls: vec![], tool_call_id: Some(call_id.to_string()), name: Some(name.to_string()) }
    }
    pub fn text(&self) -> String {
        self.parts.iter().map(|p| match p {
            Part::Text(t) => t.clone(),
            Part::Image { .. } => String::new(),
        }).collect::<Vec<_>>().join("")
    }
}

#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct CallRequest {
    pub provider: ProviderSpec,
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub messages: Vec<Msg>,
    pub tools: Vec<ToolDef>,
    pub max_tokens: u32,
    pub temperature: Option<f64>,
}

#[derive(Debug, Clone)]
pub enum StreamEvent {
    TextDelta(String),
    ReasoningDelta(String),
    ToolCallStart { call_id: String, name: String },
    ToolCallArgsDelta { call_id: String, delta: String },
    ToolCallsFinished(Vec<ToolCallItem>),
    Usage { input: u64, output: u64 },
    Done { stop_reason: String },
}

pub struct StreamResult {
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCallItem>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub stop_reason: String,
}

/// Run a streaming call; events are forwarded on `tx` while the aggregate
/// result is returned when the stream completes.
pub async fn stream_call(
    client: &reqwest::Client,
    req: CallRequest,
    tx: mpsc::Sender<StreamEvent>,
) -> Result<StreamResult, String> {
    if req.provider.no_key_needed {
        // ok
    } else if req.api_key.trim().is_empty() {
        return Err(format!(
            "No API key configured for {}. Open Settings → Models to connect via signup or API key.",
            req.provider.display_name
        ));
    }
    match req.provider.protocol {
        Protocol::OpenaiCompletions => stream_openai(client, req, tx).await,
        Protocol::AnthropicMessages => stream_anthropic(client, req, tx).await,
        Protocol::GoogleGenerativeAi => stream_google(client, req, tx).await,
    }
}

/* ----------------------------- OpenAI family ----------------------------- */

fn openai_content_parts(parts: &[Part]) -> Value {
    if parts.len() == 1 && matches!(parts[0], Part::Text(_)) {
        if let Part::Text(t) = &parts[0] {
            return Value::String(t.clone());
        }
    }
    let arr: Vec<Value> = parts
        .iter()
        .map(|p| match p {
            Part::Text(t) => json!({"type": "text", "text": t}),
            Part::Image { data_url } => json!({"type": "image_url", "image_url": {"url": data_url}}),
        })
        .collect();
    Value::Array(arr)
}

fn openai_payload(req: &CallRequest) -> Value {
    let mut messages = Vec::new();
    for m in &req.messages {
        let mut obj = json!({"role": m.role});
        match m.role.as_str() {
            "tool" => {
                obj["tool_call_id"] = json!(m.tool_call_id.clone().unwrap_or_default());
                obj["content"] = json!(m.text());
            }
            "assistant" => {
                let t = m.text();
                obj["content"] = if t.is_empty() { Value::Null } else { json!(t) };
                if !m.tool_calls.is_empty() {
                    let calls: Vec<Value> = m.tool_calls.iter().map(|c| {
                        json!({
                            "id": c.id,
                            "type": "function",
                            "function": {"name": c.name, "arguments": c.arguments}
                        })
                    }).collect();
                    obj["tool_calls"] = Value::Array(calls);
                }
            }
            _ => {
                obj["content"] = openai_content_parts(&m.parts);
            }
        }
        if let Some(n) = &m.name {
            if m.role == "tool" {
                obj["name"] = json!(n);
            }
        }
        messages.push(obj);
    }

    let mut payload = json!({
        "model": req.model,
        "messages": messages,
        "stream": true,
    });
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req.tools.iter().map(|t| {
            json!({"type": "function", "function": {
                "name": t.name, "description": t.description,
                "parameters": t.parameters
            }})
        }).collect();
        payload["tools"] = Value::Array(tools);
    }
    if let Some(t) = req.temperature {
        payload["temperature"] = json!(t);
    }
    if req.max_tokens > 0 {
        // max_completion_tokens is the modern field; fall back is handled by
        // gateways that ignore unknown fields.
        payload["max_tokens"] = json!(req.max_tokens);
    }
    if req.provider.stream_usage {
        payload["stream_options"] = json!({"include_usage": true});
    }
    payload
}

async fn stream_openai(
    client: &reqwest::Client,
    req: CallRequest,
    tx: mpsc::Sender<StreamEvent>,
) -> Result<StreamResult, String> {
    let url = format!("{}/chat/completions", req.base_url.trim_end_matches('/'));
    let payload = openai_payload(&req);
    let mut auth = req.api_key.clone();
    if auth.trim().is_empty() {
        auth = "no-key".into();
    }
    let mut rb = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", auth))
        .json(&payload);
    if req.provider.id == "openrouter" {
        rb = rb.header("HTTP-Referer", "https://cbmix.local").header("X-Title", "Cbmix");
    }
    let resp = rb
        .send()
        .await
        .map_err(|e| format!("{}: request failed: {}", req.provider.display_name, e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("{} returned {}: {}", req.provider.display_name, status, clip(&body, 600)));
    }

    let mut state = OpenAiStreamState::default();
    sse_loop(resp, |data| {
        state.ingest(&data, &tx)?;
        Ok(())
    })
    .await?;

    let tool_calls: Vec<ToolCallItem> = state
        .calls
        .into_iter()
        .map(|(_, c)| ToolCallItem {
            id: c.id,
            name: c.name,
            arguments: c.args,
        })
        .collect();
    if !tool_calls.is_empty() {
        let _ = tx.send(StreamEvent::ToolCallsFinished(tool_calls.clone())).await;
    }
    Ok(StreamResult {
        text: std::mem::take(&mut state.text),
        reasoning: std::mem::take(&mut state.reasoning),
        tool_calls,
        input_tokens: state.input_tokens,
        output_tokens: state.output_tokens,
        stop_reason: state.stop_reason,
    })
}

#[derive(Default)]
struct OpenAiStreamState {
    text: String,
    reasoning: String,
    calls: std::collections::BTreeMap<i64, PendingCall>,
    input_tokens: u64,
    output_tokens: u64,
    stop_reason: String,
}

#[derive(Default, Clone)]
struct PendingCall {
    id: String,
    name: String,
    args: String,
    announced: bool,
}

impl OpenAiStreamState {
    fn ingest(&mut self, data: &str, tx: &mpsc::Sender<StreamEvent>) -> Result<(), String> {
        let v: Value = serde_json::from_str(data).map_err(|e| format!("bad sse json: {}", e))?;
        if let Some(usage) = v.get("usage").filter(|u| !u.is_null()) {
            self.input_tokens = usage.get("prompt_tokens").and_then(|x| x.as_u64()).unwrap_or(self.input_tokens);
            self.output_tokens = usage.get("completion_tokens").and_then(|x| x.as_u64()).unwrap_or(self.output_tokens);
        }
        if let Some(err) = v.get("error") {
            return Err(format!("provider stream error: {}", err));
        }
        let choices = v.get("choices").and_then(|c| c.as_array()).cloned().unwrap_or_default();
        for choice in choices {
            if let Some(fr) = choice.get("finish_reason").and_then(|f| f.as_str()) {
                if !fr.is_empty() {
                    self.stop_reason = fr.to_string();
                }
            }
            let delta = match choice.get("delta") {
                Some(d) if !d.is_null() => d.clone(),
                _ => continue,
            };
            if let Some(tc) = delta.get("content") {
                match tc {
                    Value::String(s) => {
                        if !s.is_empty() {
                            self.text.push_str(s);
                            let _ = tx.try_send(StreamEvent::TextDelta(s.clone()));
                        }
                    }
                    Value::Array(parts) => {
                        for p in parts {
                            if let Some(s) = p.get("text").and_then(|t| t.as_str()) {
                                self.text.push_str(s);
                                let _ = tx.try_send(StreamEvent::TextDelta(s.to_string()));
                            }
                        }
                    }
                    _ => {}
                }
            }
            let reasoning = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(|r| r.as_str());
            if let Some(s) = reasoning {
                if !s.is_empty() {
                    self.reasoning.push_str(s);
                    let _ = tx.try_send(StreamEvent::ReasoningDelta(s.to_string()));
                }
            }
            if let Some(calls) = delta.get("tool_calls").and_then(|c| c.as_array()) {
                for c in calls {
                    let idx = c.get("index").and_then(|i| i.as_i64()).unwrap_or(0);
                    let entry = self.calls.entry(idx).or_default();
                    if let Some(id) = c.get("id").and_then(|i| i.as_str()) {
                        if !id.is_empty() && entry.id.is_empty() {
                            entry.id = id.to_string();
                        }
                    }
                    if let Some(f) = c.get("function") {
                        if let Some(n) = f.get("name").and_then(|n| n.as_str()) {
                            if !n.is_empty() {
                                entry.name.push_str(n);
                            }
                        }
                        if let Some(a) = f.get("arguments").and_then(|a| a.as_str()) {
                            entry.args.push_str(a);
                            if !entry.announced && !entry.name.is_empty() {
                                entry.announced = true;
                                let call_id = if entry.id.is_empty() { new_id("call") } else { entry.id.clone() };
                                entry.id = call_id.clone();
                                let _ = tx.try_send(StreamEvent::ToolCallStart { call_id, name: entry.name.clone() });
                            }
                            if !a.is_empty() {
                                let _ = tx.try_send(StreamEvent::ToolCallArgsDelta { call_id: entry.id.clone(), delta: a.to_string() });
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/* --------------------------- Anthropic family ---------------------------- */

fn image_data_url_parts(data_url: &str) -> Option<(String, String)> {
    // data:image/png;base64,XXXX
    let rest = data_url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.split(';').next()?.to_string();
    Some((mime, data.to_string()))
}

fn anthropic_payload(req: &CallRequest) -> Value {
    let mut system = String::new();
    let mut messages: Vec<Value> = Vec::new();

    for m in &req.messages {
        match m.role.as_str() {
            "system" => {
                if !system.is_empty() {
                    system.push_str("\n\n");
                }
                system.push_str(&m.text());
            }
            "user" => {
                let blocks: Vec<Value> = m.parts.iter().map(|p| match p {
                    Part::Text(t) => json!({"type": "text", "text": t}),
                    Part::Image { data_url } => match image_data_url_parts(data_url) {
                        Some((mime, data)) => json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": data}}),
                        None => json!({"type": "text", "text": "[unreadable image]"}),
                    },
                }).collect();
                messages.push(json!({"role": "user", "content": blocks}));
            }
            "assistant" => {
                let mut blocks = Vec::new();
                let t = m.text();
                if !t.is_empty() {
                    blocks.push(json!({"type": "text", "text": t}));
                }
                for c in &m.tool_calls {
                    let input = serde_json::from_str::<Value>(&c.arguments).unwrap_or(json!({}));
                    blocks.push(json!({"type": "tool_use", "id": c.id, "name": c.name, "input": input}));
                }
                messages.push(json!({"role": "assistant", "content": blocks}));
            }
            "tool" => {
                let block = json!({
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                    "content": [{"type": "text", "text": m.text()}]
                });
                // Anthropic expects tool_result inside a user message; merge
                // consecutive tool results into one user message.
                let merged = match messages.last_mut() {
                    Some(last) if last.get("role").and_then(|r| r.as_str()) == Some("user")
                        && last.get("content").and_then(|c| c.as_array()).map(|a| !a.is_empty() && a[0].get("type").and_then(|t| t.as_str()) == Some("tool_result")).unwrap_or(false) =>
                    {
                        last["content"].as_array_mut().unwrap().push(block);
                        None
                    }
                    _ => Some(json!({"role": "user", "content": [block]})),
                };
                if let Some(mm) = merged {
                    messages.push(mm);
                }
            }
            _ => {}
        }
    }

    let tools: Vec<Value> = req.tools.iter().map(|t| {
        json!({"name": t.name, "description": t.description, "input_schema": t.parameters})
    }).collect();

    let mut payload = json!({
        "model": req.model,
        "max_tokens": if req.max_tokens > 0 { req.max_tokens } else { 16384 },
        "messages": messages,
        "stream": true,
    });
    if !system.is_empty() {
        payload["system"] = json!(system);
    }
    if !tools.is_empty() {
        payload["tools"] = Value::Array(tools);
    }
    payload
}

async fn stream_anthropic(
    client: &reqwest::Client,
    req: CallRequest,
    tx: mpsc::Sender<StreamEvent>,
) -> Result<StreamResult, String> {
    let url = format!("{}/v1/messages", req.base_url.trim_end_matches('/'));
    let payload = anthropic_payload(&req);
    let key = if req.api_key.trim().is_empty() { "no-key" } else { req.api_key.trim() };
    let resp = client
        .post(&url)
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Anthropic: request failed: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Anthropic returned {}: {}", status, clip(&body, 600)));
    }

    let mut text = String::new();
    let mut reasoning = String::new();
    let mut input_tokens = 0u64;
    let mut output_tokens = 0u64;
    let mut stop_reason = String::new();
    let mut blocks: std::collections::BTreeMap<i64, (String, String, String)> = Default::default(); // idx -> (id, name, args)

    sse_loop(resp, |data| {
        let v: Value = serde_json::from_str(data).map_err(|e| format!("bad sse json: {}", e))?;
        let kind = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match kind {
            "message_start" => {
                input_tokens = v.pointer("/message/usage/input_tokens").and_then(|x| x.as_u64()).unwrap_or(input_tokens);
            }
            "content_block_start" => {
                let idx = v.get("index").and_then(|i| i.as_i64()).unwrap_or(0);
                if let Some(block) = v.get("content_block") {
                    let bt = block.get("type").and_then(|t| t.as_str()).unwrap_or("");
                    if bt == "tool_use" {
                        let id = block.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
                        let name = block.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                        blocks.insert(idx, (id.clone(), name.clone(), String::new()));
                        let _ = tx.try_send(StreamEvent::ToolCallStart { call_id: id, name });
                    }
                }
            }
            "content_block_delta" => {
                let idx = v.get("index").and_then(|i| i.as_i64()).unwrap_or(0);
                let delta = v.get("delta").cloned().unwrap_or(Value::Null);
                let dt = delta.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match dt {
                    "text_delta" => {
                        if let Some(s) = delta.get("text").and_then(|t| t.as_str()) {
                            text.push_str(s);
                            let _ = tx.try_send(StreamEvent::TextDelta(s.to_string()));
                        }
                    }
                    "thinking_delta" => {
                        if let Some(s) = delta.get("thinking").and_then(|t| t.as_str()) {
                            reasoning.push_str(s);
                            let _ = tx.try_send(StreamEvent::ReasoningDelta(s.to_string()));
                        }
                    }
                    "input_json_delta" => {
                        if let Some(s) = delta.get("partial_json").and_then(|t| t.as_str()) {
                            if let Some(entry) = blocks.get_mut(&idx) {
                                entry.2.push_str(s);
                                let _ = tx.try_send(StreamEvent::ToolCallArgsDelta { call_id: entry.0.clone(), delta: s.to_string() });
                            }
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(sr) = v.pointer("/delta/stop_reason").and_then(|x| x.as_str()) {
                    stop_reason = sr.to_string();
                }
                if let Some(ot) = v.pointer("/usage/output_tokens").and_then(|x| x.as_u64()) {
                    output_tokens = ot;
                }
            }
            _ => {}
        }
        Ok(())
    })
    .await?;

    let tool_calls: Vec<ToolCallItem> = blocks
        .into_iter()
        .filter(|(_, (_, name, _))| !name.is_empty())
        .map(|(_, (id, name, args))| ToolCallItem { id, name, arguments: if args.is_empty() { "{}".into() } else { args } })
        .collect();
    if !tool_calls.is_empty() {
        let _ = tx.send(StreamEvent::ToolCallsFinished(tool_calls.clone())).await;
    }
    Ok(StreamResult { text, reasoning, tool_calls, input_tokens, output_tokens, stop_reason })
}

/* ----------------------------- Google family ----------------------------- */

fn google_payload(req: &CallRequest) -> Value {
    let mut system = String::new();
    let mut contents: Vec<Value> = Vec::new();

    for m in &req.messages {
        match m.role.as_str() {
            "system" => {
                if !system.is_empty() {
                    system.push_str("\n\n");
                }
                system.push_str(&m.text());
            }
            "user" => {
                let parts: Vec<Value> = m.parts.iter().map(|p| match p {
                    Part::Text(t) => json!({"text": t}),
                    Part::Image { data_url } => match image_data_url_parts(data_url) {
                        Some((mime, data)) => json!({"inlineData": {"mimeType": mime, "data": data}}),
                        None => json!({"text": "[unreadable image]"}),
                    },
                }).collect();
                contents.push(json!({"role": "user", "parts": parts}));
            }
            "assistant" => {
                let mut parts = Vec::new();
                let t = m.text();
                if !t.is_empty() {
                    parts.push(json!({"text": t}));
                }
                for c in &m.tool_calls {
                    let args = serde_json::from_str::<Value>(&c.arguments).unwrap_or(json!({}));
                    parts.push(json!({"functionCall": {"name": c.name, "args": args}}));
                }
                if parts.is_empty() {
                    parts.push(json!({"text": ""}));
                }
                contents.push(json!({"role": "model", "parts": parts}));
            }
            "tool" => {
                let name = m.name.clone().unwrap_or_default();
                let out = m.text();
                let resp = serde_json::from_str::<Value>(&out).unwrap_or(json!({"result": out}));
                let parts = json!([{"functionResponse": {"name": name, "response": {"result": resp}}}]);
                contents.push(json!({"role": "user", "parts": parts}));
            }
            _ => {}
        }
    }

    let mut payload = json!({"contents": contents});
    if !system.is_empty() {
        payload["systemInstruction"] = json!({"parts": [{"text": system}]});
    }
    if !req.tools.is_empty() {
        let decls: Vec<Value> = req.tools.iter().map(|t| {
            json!({"name": t.name, "description": t.description, "parameters": t.parameters})
        }).collect();
        payload["tools"] = json!([{"functionDeclarations": decls}]);
    }
    payload
}

async fn stream_google(
    client: &reqwest::Client,
    req: CallRequest,
    tx: mpsc::Sender<StreamEvent>,
) -> Result<StreamResult, String> {
    let url = format!(
        "{}/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
        req.base_url.trim_end_matches('/'),
        req.model,
        if req.api_key.trim().is_empty() { "no-key" } else { req.api_key.trim() }
    );
    let payload = google_payload(&req);
    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Gemini: request failed: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Gemini returned {}: {}", status, clip(&body, 600)));
    }

    let mut text = String::new();
    let mut reasoning = String::new();
    let mut input_tokens = 0u64;
    let mut output_tokens = 0u64;
    let mut stop_reason = String::new();
    let mut seq = 0i64;
    let mut calls: Vec<ToolCallItem> = Vec::new();

    sse_loop(resp, |data| {
        let v: Value = serde_json::from_str(data).map_err(|e| format!("bad sse json: {}", e))?;
        if let Some(err) = v.get("error") {
            return Err(format!("provider stream error: {}", err));
        }
        if let Some(usage) = v.get("usageMetadata") {
            input_tokens = usage.get("promptTokenCount").and_then(|x| x.as_u64()).unwrap_or(input_tokens);
            output_tokens = usage.get("candidatesTokenCount").and_then(|x| x.as_u64()).unwrap_or(output_tokens);
        }
        if let Some(fr) = v.pointer("/candidates/0/finishReason").and_then(|x| x.as_str()) {
            stop_reason = fr.to_string();
        }
        if let Some(parts) = v.pointer("/candidates/0/content/parts").and_then(|p| p.as_array()) {
            for p in parts {
                if let Some(fc) = p.get("functionCall") {
                    let name = fc.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                    let args = fc.get("args").cloned().unwrap_or(json!({}));
                    seq += 1;
                    let call_id = format!("call_{}", new_id("g"));
                    let args_str = serde_json::to_string(&args).unwrap_or_else(|_| "{}".into());
                    calls.push(ToolCallItem { id: call_id.clone(), name: name.clone(), arguments: args_str.clone() });
                    let _ = tx.try_send(StreamEvent::ToolCallStart { call_id: call_id.clone(), name });
                    let _ = tx.try_send(StreamEvent::ToolCallArgsDelta { call_id, delta: args_str });
                }
                // reasoning chunks (gemini thinking) appear as "thought" parts
                if let Some(s) = p.get("text").and_then(|t| t.as_str()) {
                    if p.get("thought").and_then(|t| t.as_bool()).unwrap_or(false) {
                        reasoning.push_str(s);
                        let _ = tx.try_send(StreamEvent::ReasoningDelta(s.to_string()));
                    } else {
                        text.push_str(s);
                        let _ = tx.try_send(StreamEvent::TextDelta(s.to_string()));
                    }
                }
            }
        }
        Ok(())
    })
    .await?;

    if !calls.is_empty() {
        let _ = tx.send(StreamEvent::ToolCallsFinished(calls.clone())).await;
    }
    let stop_reason = if stop_reason.is_empty() { "stop".to_string() } else { stop_reason };
    Ok(StreamResult { text, reasoning, tool_calls: calls, input_tokens, output_tokens, stop_reason })
}

/* --------------------------------- SSE ----------------------------------- */

async fn sse_loop<F>(resp: reqwest::Response, mut on_data: F) -> Result<(), String>
where
    F: FnMut(&str) -> Result<(), String>,
{
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::with_capacity(8192);
    loop {
        let chunk = match tokio::time::timeout(std::time::Duration::from_secs(300), stream.next()).await {
            Ok(Some(Ok(b))) => b,
            Ok(Some(Err(e))) => {
                if !buf.is_empty() {
                    process_buffer(&mut buf, &mut on_data)?;
                }
                return Err(format!("stream interrupted: {}", e));
            }
            Ok(None) => break,
            Err(_) => {
                return Err("stream timed out (no data for 300s)".into());
            }
        };
        buf.extend_from_slice(&chunk);
        process_buffer(&mut buf, &mut on_data)?;
    }
    process_buffer(&mut buf, &mut on_data)?;
    Ok(())
}

fn process_buffer<F>(buf: &mut Vec<u8>, on_data: &mut F) -> Result<(), String>
where
    F: FnMut(&str) -> Result<(), String>,
{
    // Split complete SSE lines; forward every `data:` payload.
    loop {
        let nl = match buf.iter().position(|&b| b == b'\n') {
            Some(i) => i,
            None => break,
        };
        let line: Vec<u8> = buf.drain(..=nl).collect();
        let line = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
        let line = line.trim_end_matches('\r');
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.trim_start();
            if data == "[DONE]" || data.is_empty() {
                continue;
            }
            on_data(data)?;
        }
    }
    Ok(())
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let c: Vec<char> = s.chars().take(n).collect();
        format!("{}…", c.iter().collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_payload_shape() {
        let spec = crate::catalog::find("deepseek").unwrap().clone();
        let req = CallRequest {
            provider: spec,
            api_key: "k".into(),
            base_url: "https://api.deepseek.com/v1".into(),
            model: "deepseek-chat".into(),
            messages: vec![
                Msg::system("be nice"),
                Msg::user("hi"),
                Msg::assistant("calling tool"),
                Msg {
                    role: "assistant".into(),
                    parts: vec![],
                    tool_calls: vec![ToolCallItem { id: "c1".into(), name: "read".into(), arguments: "{}".into() }],
                    tool_call_id: None,
                    name: None,
                },
                Msg::tool_result("c1", "read", "file body"),
            ],
            tools: vec![ToolDef { name: "read".into(), description: "d".into(), parameters: json!({"type": "object"}) }],
            max_tokens: 100,
            temperature: None,
        };
        let p = openai_payload(&req);
        assert_eq!(p["stream"], json!(true));
        assert_eq!(p["messages"].as_array().unwrap().len(), 5);
        assert_eq!(p["messages"][3]["tool_calls"][0]["id"], json!("c1"));
        assert_eq!(p["messages"][4]["tool_call_id"], json!("c1"));
        assert!(p.get("stream_options").is_some());
    }

    #[test]
    fn anthropic_merges_tool_results() {
        let spec = crate::catalog::find("anthropic").unwrap().clone();
        let req = CallRequest {
            provider: spec,
            api_key: "k".into(),
            base_url: "https://api.anthropic.com".into(),
            model: "claude-sonnet-4-5".into(),
            messages: vec![
                Msg::system("sys"),
                Msg::user("do it"),
                Msg { role: "assistant".into(), parts: vec![], tool_calls: vec![ToolCallItem { id: "t1".into(), name: "bash".into(), arguments: "{}".into() }], tool_call_id: None, name: None },
                Msg::tool_result("t1", "bash", "ok"),
                Msg::tool_result("t2", "bash", "ok2"),
            ],
            tools: vec![],
            max_tokens: 0,
            temperature: None,
        };
        let p = anthropic_payload(&req);
        assert_eq!(p["system"], json!("sys"));
        let msgs = p["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3); // user, assistant, merged user w/ 2 tool_results
        assert_eq!(msgs[2]["content"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn google_shape() {
        let spec = crate::catalog::find("google").unwrap().clone();
        let req = CallRequest {
            provider: spec,
            api_key: "k".into(),
            base_url: "https://generativelanguage.googleapis.com".into(),
            model: "gemini-2.5-flash".into(),
            messages: vec![Msg::system("s"), Msg::user("u"), Msg::tool_result("x", "bash", "{\"out\":1}")],
            tools: vec![ToolDef { name: "bash".into(), description: "d".into(), parameters: json!({"type": "object"}) }],
            max_tokens: 0,
            temperature: None,
        };
        let p = google_payload(&req);
        assert!(p["systemInstruction"].is_object());
        assert_eq!(p["contents"].as_array().unwrap().len(), 2); // user + tool result (system -> systemInstruction)
        assert!(p["tools"][0]["functionDeclarations"].as_array().unwrap().len() == 1);
    }
}
