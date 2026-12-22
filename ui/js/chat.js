// chat.js — conversation rendering, composer, popups, SSE streaming.
import { api } from "./api.js";
import { t, applyStatic } from "./i18n.js";
import { renderMarkdown, mdToPlain } from "./md.js";
import { toast, esc, updateModelChip, updatePermissionChip, loadSessions, renderSessions } from "./app.js";

const $ = (sel) => document.querySelector(sel);

export class ChatController {
  constructor(state) {
    this.state = state;
    this.streamingEl = null;     // provisional assistant node while streaming
    this.streamingText = "";
    this.reasoningEl = null;
    this.reasoningText = "";
    this.lastUsage = null;
    this.slashIndex = -1;
    this.modelFilter = "";
  }

  init() {
    const input = $("#composer-input");
    input.addEventListener("input", () => {
      this.autosize(input);
      this.maybeSlashPopup(input.value);
    });
    input.addEventListener("keydown", (e) => {
      const enterSends = (this.state.settings?.enter_behavior || "send") === "send";
      if (e.key === "Enter" && !e.shiftKey) {
        if (this.slashOpen()) { this.slashCommit(input); e.preventDefault(); return; }
        if (enterSends) { e.preventDefault(); this.send(); }
      }
      if (e.key === "Tab" && this.slashOpen()) {
        this.slashCommit(input); e.preventDefault();
      }
      if (e.key === "ArrowDown" && this.slashOpen()) { this.slashMove(1); e.preventDefault(); }
      if (e.key === "ArrowUp" && this.slashOpen()) { this.slashMove(-1); e.preventDefault(); }
    });
    $("#btn-send").addEventListener("click", () => this.send());
    $("#btn-stop").addEventListener("click", () => this.stop());
    $("#btn-attach").addEventListener("click", () => $("#file-input").click());
    $("#file-input").addEventListener("change", async (e) => {
      for (const file of e.target.files) {
        try {
          const att = await api.upload(file);
          this.state.attachments.push(att);
          this.renderAttachRail();
        } catch (err) {
          toast("upload failed: " + err.message, "error");
        }
      }
      e.target.value = "";
    });

    // approval card
    $("#approval-allow").addEventListener("click", () => this.approvePending(true));
    $("#approval-reject").addEventListener("click", () => this.approvePending(false));

    // message copy buttons (event delegation)
    $("#messages").addEventListener("click", (e) => {
      const copyBtn = e.target.closest("[data-copy]");
      if (copyBtn) {
        const pre = document.querySelector(`pre[data-fence="${copyBtn.dataset.copy}"] code`);
        if (pre) {
          navigator.clipboard.writeText(pre.textContent).then(() => toast(t("copied")));
        }
        return;
      }
      const msgCopy = e.target.closest("[data-copy-msg]");
      if (msgCopy) {
        const idx = Number(msgCopy.dataset.copyMsg);
        const ev = this.state.events[idx];
        if (ev?.text) navigator.clipboard.writeText(ev.text).then(() => toast(t("copied")));
        return;
      }
      const forkBtn = e.target.closest("[data-fork-at]");
      if (forkBtn) this.forkAt(Number(forkBtn.dataset.forkAt));
      const img = e.target.closest(".assistant-md img");
      if (img) {
        const lb = document.createElement("div");
        lb.className = "lightbox";
        lb.innerHTML = `<img src="${img.src}">`;
        lb.addEventListener("click", () => lb.remove());
        document.body.appendChild(lb);
      }
    });
  }

  autosize(input) {
    input.style.height = "auto";
    input.style.height = Math.min(220, input.scrollHeight) + "px";
  }

  /* ----------------------------- sending ----------------------------- */
  async send(text) {
    const input = $("#composer-input");
    const value = (text !== undefined ? text : input.value).trim();
    if (!value && !this.state.attachments.length) return;
    if (!this.state.currentSession) return;

    if (!this.state.settings?.default_model?.provider) {
      const anyConfigured = this.state.providers.some((p) => p.configured || p.env_present || p.no_key_needed);
      if (!anyConfigured) {
        toast(t("no_provider_title"), "error");
        return;
      }
    }

    if (value.startsWith("/")) {
      const handled = await this.slashCommand(value);
      if (handled) {
        input.value = "";
        this.autosize(input);
        return;
      }
    }

    input.value = "";
    this.autosize(input);
    $("#slash-popup").hidden = true;
    try {
      const attachmentIds = this.state.attachments.map((a) => a.id);
      await api.post(`/api/sessions/${this.state.currentSession}/prompt`, {
        text: value,
        attachments: attachmentIds,
      });
      this.state.attachments = [];
      this.renderAttachRail();
      this.setRunning(true);
    } catch (e) {
      toast(t("send_failed") + ": " + e.message, "error");
    }
  }

  setRunning(on) {
    this.state.running = on;
    $("#btn-stop").hidden = !on;
    $("#btn-send").disabled = false;
    if (!on) {
      this.streamingEl = null;
      this.reasoningEl = null;
    }
    renderSessions();
  }

  async stop() {
    if (this.state.currentSession) {
      await api.post(`/api/sessions/${this.state.currentSession}/stop`);
    }
  }

  async forkAt(eventIndex) {
    const h = await api.post(`/api/sessions/${this.state.currentSession}/fork`, { at_event: eventIndex });
    await loadSessions(); renderSessions();
    const { openSession } = await import("./app.js");
    openSession(h.id);
  }

  handleEscape(targetIsInput) {
    if (this.state.pendingApproval) {
      this.approvePending(false);
      return;
    }
    // double-esc stops generation
    const now = Date.now();
    if (now - (this._lastEsc || 0) < 600) {
      this.stop();
      this._lastEsc = 0;
    } else {
      this._lastEsc = now;
    }
    if (targetIsInput) $("#composer-input").focus();
  }

  /* ---------------------------- slash popup --------------------------- */
  slashOpen() { return !$("#slash-popup").hidden; }

  commands() {
    return [
      { cmd: "/model", desc: "Pick the model for this session", fn: () => this.openModelPopup() },
      { cmd: "/plan", desc: "Toggle plan mode", fn: async () => $("#chip-plan").click() },
      { cmd: "/permission", desc: "Cycle permission presets", fn: () => $("#chip-permission").click() },
      { cmd: "/export", desc: "Export session as Markdown", fn: () => api.download(`/api/sessions/${this.state.currentSession}/export?format=markdown`, "cbmix-session.md") },
      { cmd: "/settings", desc: "Open settings", fn: async () => { const { SettingsController } = await import("./settings.js"); } },
      { cmd: "/clear", desc: "Start a fresh session", fn: async () => { const { newSession } = await import("./app.js"); newSession(); } },
      { cmd: "/help", desc: "Show the guide panel", fn: async () => { const { PanelsController } = await import("./panels.js"); } },
    ];
  }

  maybeSlashPopup(value) {
    const pop = $("#slash-popup");
    if (!value.startsWith("/") || value.includes("\n")) { pop.hidden = true; return; }
    const matches = this.commands().filter((c) => c.cmd.startsWith(value.split(" ")[0]));
    if (!matches.length) { pop.hidden = true; return; }
    this.slashIndex = Math.min(this.slashIndex < 0 ? 0 : this.slashIndex, matches.length - 1);
    pop.innerHTML =
      `<div class="pop-title">Commands</div>` +
      matches
        .map((c, i) => `<button class="pop-item ${i === this.slashIndex ? "selected" : ""}" data-cmd="${c.cmd}"><b>${c.cmd}</b><span class="pmeta">${esc(c.desc)}</span></button>`)
        .join("");
    pop.hidden = false;
    pop.querySelectorAll("[data-cmd]").forEach((b, i) => {
      b.addEventListener("click", () => {
        this.slashIndex = i;
        this.slashCommit($("#composer-input"));
      });
      b.addEventListener("mousemove", () => {
        this.slashIndex = i;
        pop.querySelectorAll(".pop-item").forEach((x, xi) => x.classList.toggle("selected", xi === i));
      });
    });
  }

  slashMove(dir) {
    const items = $("#slash-popup").querySelectorAll(".pop-item");
    if (!items.length) return;
    this.slashIndex = (this.slashIndex + dir + items.length) % items.length;
    items.forEach((x, i) => x.classList.toggle("selected", i === this.slashIndex));
  }

  slashCommit(input) {
    const items = $("#slash-popup").querySelectorAll("[data-cmd]");
    const chosen = items[this.slashIndex]?.dataset.cmd || items[0]?.dataset.cmd;
    $("#slash-popup").hidden = true;
    if (chosen) {
      input.value = chosen;
      this.send();
    }
  }

  async slashCommand(value) {
    const cmd = value.split(" ")[0];
    const c = this.commands().find((x) => x.cmd === cmd);
    if (c) {
      await c.fn();
      return true;
    }
    return false;
  }

  /* ---------------------------- model popup --------------------------- */
  openModelPopup() {
    const pop = $("#model-popup");
    pop.hidden = false;
    this.renderModelPopup();
  }

  renderModelPopup() {
    const pop = $("#model-popup");
    const providers = this.state.providers.filter((p) => p.configured || p.env_present || p.no_key_needed);
    const filter = (this.modelFilter || "").toLowerCase();
    let html = `<input id="model-filter" type="text" placeholder="Filter models…" style="width:100%;margin:4px 0 8px;padding:8px 10px;border:1px solid var(--line-2);border-radius:8px;background:var(--bg);color:var(--ink)">`;
    if (!providers.length) {
      html += `<div class="pop-empty">${esc(t("no_provider_title"))}<br><br><button class="btn btn-primary btn-sm" id="pop-open-settings">${esc(t("open_settings"))}</button></div>`;
    }
    for (const p of providers) {
      const models = (p.default_models || []).filter((m) => !filter || m.toLowerCase().includes(filter));
      if (filter && !models.length && !p.display_name.toLowerCase().includes(filter)) continue;
      html += `<div class="pop-title">${esc(p.display_name)}</div>`;
      for (const m of models) {
        const isDefault = this.state.settings.default_model.provider === p.id && this.state.settings.default_model.model === m;
        html += `<button class="pop-item" data-provider="${p.id}" data-model="${esc(m)}">${esc(m)} ${isDefault ? '<span class="pmeta" style="color:var(--red)">default</span>' : ""}</button>`;
      }
    }
    pop.innerHTML = html;
    const filterInput = $("#model-filter");
    filterInput.value = this.modelFilter || "";
    filterInput.addEventListener("input", (e) => {
      this.modelFilter = e.target.value;
      this.renderModelPopup();
      $("#model-filter").focus();
    });
    filterInput.addEventListener("keydown", (e) => {
      if (e.key === "Escape") { pop.hidden = true; e.stopPropagation(); }
    });
    pop.querySelectorAll("[data-provider]").forEach((b) => {
      b.addEventListener("click", async () => {
        const provider = b.dataset.provider;
        const model = b.dataset.model;
        if (this.state.currentSession) {
          await api.patch(`/api/sessions/${this.state.currentSession}`, { provider, model });
        }
        this.state.settings = await api.patch("/api/settings", {
          default_model: { provider, model },
        });
        updateModelChip();
        pop.hidden = true;
      });
    });
    const openSettingsBtn = $("#pop-open-settings");
    if (openSettingsBtn) openSettingsBtn.addEventListener("click", async () => {
      pop.hidden = true;
      const { SettingsController } = await import("./settings.js");
    });
  }

  /* ----------------------------- streaming ---------------------------- */
  attachStream() {
    this.closeStream();
    if (!this.state.currentSession) return;
    const sid = this.state.currentSession;
    this.state.stream = api.sessionStream(sid, {
      onSnapshot: (snap) => {
        if (sid !== this.state.currentSession) return;
        this.state.events = snap.events;
        this.state.todos = snap.todos || [];
        this.renderAll();
      },
      onEvent: (kind, ev) => {
        if (sid !== this.state.currentSession) return;
        this.handleEvent(kind, ev);
      },
      onError: () => toast(t("disconnected_stream"), "error"),
    });
  }

  closeStream() {
    if (this.state.stream) {
      this.state.stream.close();
      this.state.stream = null;
    }
  }

  handleEvent(kind, ev) {
    const S = this.state;
    switch (kind) {
      case "snapshot":
        this.renderAll();
        return;
      case "delta": {
        S.running = true;
        $("#btn-stop").hidden = false;
        if (!this.streamingEl) {
          const { node } = this.renderAssistantProvisional();
          this.streamingEl = node;
          this.streamingText = "";
        }
        this.streamingText += ev.text || "";
        this.renderStreamingMarkdown();
        this.scrollBottom();
        return;
      }
      case "reasoning_delta": {
        if (!this.reasoningEl) {
          this.reasoningEl = this.renderReasoningProvisional();
        }
        this.reasoningText += ev.text || "";
        const body = this.reasoningEl.querySelector(".reasoning-body");
        body.textContent = this.reasoningText;
        this.scrollBottom();
        return;
      }
      case "assistant": {
        S.events.push(ev);
        this.streamingEl = null;
        this.streamingText = "";
        this.appendEvent(ev);
        this.scrollBottom();
        return;
      }
      case "reasoning": {
        S.events.push(ev);
        this.reasoningEl = null;
        this.reasoningText = "";
        this.appendEvent(ev);
        return;
      }
      case "user": {
        S.events.push(ev);
        this.appendEvent(ev);
        this.setRunning(true);
        this.scrollBottom();
        return;
      }
      case "tool_call": {
        S.events.push(ev);
        S.runningTools[ev.call_id] = true;
        this.appendEvent(ev);
        this.scrollBottom();
        return;
      }
      case "tool_result": {
        S.events.push(ev);
        delete S.runningTools[ev.call_id];
        this.appendEvent(ev);
        this.scrollBottom();
        return;
      }
      case "todo": {
        S.events.push(ev);
        S.todos = ev.items || [];
        this.appendEvent(ev);
        return;
      }
      case "plan": {
        S.events.push(ev);
        this.appendEvent(ev);
        this.scrollBottom();
        return;
      }
      case "plan_decision": {
        S.events.push(ev);
        toast(ev.approved ? t("plan_approved") : t("plan_rejected"));
        this.appendEvent(ev);
        return;
      }
      case "approval_request": {
        S.pendingApproval = { call_id: ev.call_id, name: ev.name, args: ev.args };
        S.events.push(ev);
        this.appendEvent(ev);
        this.showApprovalCard(ev);
        return;
      }
      case "approval_response": {
        S.pendingApproval = null;
        $("#approval-card").hidden = true;
        S.events.push(ev);
        this.appendEvent(ev);
        return;
      }
      case "question": {
        S.events.push(ev);
        this.appendEvent(ev);
        this.scrollBottom();
        return;
      }
      case "answer": {
        S.events.push(ev);
        this.appendEvent(ev);
        return;
      }
      case "error": {
        S.events.push(ev);
        this.setRunning(false);
        this.appendEvent(ev);
        this.scrollBottom();
        return;
      }
      case "usage": {
        S.events.push(ev);
        this.appendEvent(ev);
        this.setRunning(false);
        return;
      }
      case "deliverable": {
        S.events.push(ev);
        this.appendEvent(ev);
        return;
      }
      case "title": {
        $("#conv-title").textContent = ev.title || $("#conv-title").textContent;
        loadSessions().then(renderSessions);
        return;
      }
      case "status": {
        const hint = $("#composer-hint");
        hint.textContent = (ev.state || "").startsWith("tool:")
          ? `→ ${ev.state.slice(5)}`
          : ev.state === "plan_review"
            ? "waiting for plan decision"
            : ev.state === "awaiting_user"
              ? "waiting for your answer"
              : "";
        return;
      }
      case "stopped": {
        this.setRunning(false);
        return;
      }
      default:
        return;
    }
  }

  /* ----------------------------- rendering ---------------------------- */
  renderAll() {
    const messages = $("#messages");
    messages.innerHTML = "";
    this.streamingEl = null;
    this.reasoningEl = null;
    this.reasoningText = "";
    this.streamingText = "";
    const S = this.state;
    $("#approval-card").hidden = true;
    S.pendingApproval = null;

    if (!S.events.length) {
      messages.innerHTML = this.heroHtml();
      this.bindHero();
      applyStatic(messages);
      return;
    }
    for (const ev of S.events) this.appendEvent(ev, messages);
    this.scrollBottom(false);
  }

  heroHtml() {
    const suggestions = [
      "Explain this codebase and draw its architecture",
      "Find and fix failing tests",
      "Refactor a module and keep tests green",
      "Write a Mozhi script that renames files by date",
    ];
    return `<div class="hero">
      <div class="hero-logo"><svg viewBox="0 0 24 24" width="52" height="52"><path d="M12 2 3 7v10l9 5 9-5V7l-9-5zm0 4.2 5.2 2.9-5.2 2.9-5.2-2.9L12 6.2zM6 12.4l4.9 2.7v4.3L6 16.7v-4.3zm12 0v4.3l-4.9 2.7v-4.3L18 12.4z" fill="currentColor"/></svg></div>
      <h2>cbmix</h2>
      <p>${esc(t("onboard_tag"))}</p>
      <div class="hero-suggestions">${suggestions.map((s) => `<button data-suggest="${esc(s)}">${esc(s)}</button>`).join("")}</div>
    </div>`;
  }

  bindHero() {
    $("#messages").querySelectorAll("[data-suggest]").forEach((b) => {
      b.addEventListener("click", () => this.send(b.dataset.suggest));
    });
  }

  appendEvent(ev, container) {
    const messages = container || $("#messages");
    const node = this.nodeForEvent(ev);
    if (node) {
      messages.appendChild(node);
      applyStatic(node);
    }
  }

  nodeForEvent(ev) {
    switch (ev.kind) {
      case "user": return this.userNode(ev);
      case "assistant": return this.assistantNode(ev);
      case "reasoning": return this.reasoningNode(ev.text || "");
      case "tool_call": return this.toolCallNode(ev);
      case "tool_result": return this.toolResultNode(ev);
      case "todo": return this.todoNode(ev.items || []);
      case "plan": return this.planNode(ev.text || "");
      case "plan_decision":
        return this.noteNode(ev.approved ? "✓ plan approved" : "✗ plan rejected");
      case "approval_response":
        return this.noteNode(ev.approved ? "✓ approved" : "✗ rejected");
      case "question": return this.questionNode(ev);
      case "answer": return this.answerNode(ev);
      case "error": return this.errorNode(ev.text || "error");
      case "usage": return this.usageNode(ev);
      case "deliverable": return this.deliverNode(ev);
      default: return null;
    }
  }

  userNode(ev) {
    const wrap = document.createElement("div");
    wrap.className = "msg-user";
    const chips = (ev.attachments || [])
      .map(
        (a) =>
          `<span class="attach-chip">${a.data_url ? `<img src="${a.data_url}">` : ""}${esc(a.name)}</span>`
      )
      .join("");
    wrap.innerHTML = `<div class="bubble">${esc(ev.text || "")}</div>${
      chips ? `<div class="attach-chips">${chips}</div>` : ""
    }`;
    return wrap;
  }

  assistantNode(ev) {
    const idx = this.state.events.indexOf(ev);
    const wrap = document.createElement("div");
    wrap.className = "msg-assistant";
    wrap.innerHTML = `
      <div class="msg-row-head">
        <span class="avatar">◆</span><span class="role-name">cbmix</span>
        <span class="msg-actions">
          <button class="icon-btn" data-copy-msg="${idx}" title="Copy"><svg viewBox="0 0 24 24" width="13" height="13"><rect x="8" y="8" width="11" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M5 15V6a2 2 0 0 1 2-2h9" fill="none" stroke="currentColor" stroke-width="1.8"/></svg></button>
          <button class="icon-btn" data-fork-at="${idx}" title="Fork here"><svg viewBox="0 0 24 24" width="13" height="13"><circle cx="6" cy="6" r="2.4" fill="none" stroke="currentColor" stroke-width="1.7"/><circle cx="6" cy="18" r="2.4" fill="none" stroke="currentColor" stroke-width="1.7"/><circle cx="18" cy="12" r="2.4" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M6 8.4v7.2M8.4 7c4 1 6.2 2.2 7.2 4.2" fill="none" stroke="currentColor" stroke-width="1.7"/></svg></button>
        </span>
      </div>
      <div class="assistant-md">${renderMarkdown(ev.text || "")}</div>`;
    return wrap;
  }

  reasoningNode(text, provisional) {
    const wrap = document.createElement("details");
    wrap.className = "reasoning";
    wrap.innerHTML = `<summary>reasoning</summary><div class="reasoning-body">${esc(text)}</div>`;
    return wrap;
  }

  renderAssistantProvisional() {
    const messages = $("#messages");
    const node = document.createElement("div");
    node.className = "msg-assistant";
    node.innerHTML = `<div class="msg-row-head"><span class="avatar">◆</span><span class="role-name">cbmix</span></div><div class="assistant-md"></div>`;
    messages.appendChild(node);
    return { node };
  }

  renderReasoningProvisional() {
    const messages = $("#messages");
    const node = this.reasoningNode("", true);
    messages.appendChild(node);
    return node;
  }

  renderStreamingMarkdown() {
    if (!this.streamingEl) return;
    const md = this.streamingEl.querySelector(".assistant-md");
    md.innerHTML = renderMarkdown(this.streamingText) + '<span class="cursor-blink"></span>';
  }

  toolCallNode(ev) {
    const wrap = document.createElement("div");
    wrap.className = "tool-card open";
    let argsPreview = "";
    try {
      const o = JSON.parse(ev.args || "{}");
      argsPreview = Object.entries(o)
        .slice(0, 2)
        .map(([k, v]) => `${k}=${String(typeof v === "string" ? v.slice(0, 70) : JSON.stringify(v).slice(0, 70))}`)
        .join(" ");
    } catch {
      argsPreview = (ev.args || "").slice(0, 90);
    }
    const icon = { bash: "$", pwsh: "$", read: "≡", read_image: "▤", write: "＋", edit: "±", apply_patch: "±", glob: "◌", grep: "⌕", web_fetch: "↓", web_search: "⌕", todo_write: "☑", plan: "☷", ask_user_question: "?", skill: "★", mozhi_run: " mz", subagent: "⇉", present: "◈", list_sessions: "≣" }[ev.name] || "⚙";
    wrap.innerHTML = `
      <div class="tool-head">
        <span class="tool-icon">${esc(icon)}</span>
        <span class="tool-name">${esc(ev.name)}</span>
        <span class="tool-args">${esc(argsPreview)}</span>
        <span class="tool-status"><span class="status-dot running" data-call="${esc(ev.call_id)}"></span></span>
      </div>
      <div class="tool-body">
        <div class="tool-args-json">${esc(ev.args || "{}")}</div>
        <pre data-out="${esc(ev.call_id)}">running…</pre>
      </div>`;
    wrap.querySelector(".tool-head").addEventListener("click", () => wrap.classList.toggle("open"));
    return wrap;
  }

  toolResultNode(ev) {
    const sel = `pre[data-out="${ev.call_id}"]`;
    const pre = document.querySelector(sel);
    const card = pre ? pre.closest(".tool-card") : null;
    const dot = document.querySelector(`.status-dot[data-call="${ev.call_id}"]`);
    if (dot) {
      dot.className = "status-dot " + (ev.ok ? "ok" : "error");
    }
    if (card && ev.name !== "todo_write") {
      card.classList.toggle("error", !ev.ok);
      const badge = ev.duration_ms ? `<span class="exit-badge ${ev.ok ? "ok" : "bad"}">${ev.ok ? "ok" : "err"} · ${ev.duration_ms}ms</span>` : `<span class="exit-badge ${ev.ok ? "ok" : "bad"}">${ev.ok ? "ok" : "err"}</span>`;
      card.querySelector(".tool-status").insertAdjacentHTML("beforeend", badge);
      pre.textContent = ev.output || "(no output)";
    }
    // re-render events list version (used by renderAll path)
    const wrap = document.createElement("div");
    wrap.style.display = "none";
    return wrap;
  }

  todoNode(items) {
    const wrap = document.createElement("div");
    wrap.className = "todo-card";
    const done = items.filter((i) => i.status === "completed").length;
    wrap.innerHTML = `<div class="todo-title">todos · ${done}/${items.length}</div>` +
      items
        .map((it) => {
          const marker = { completed: "✓", in_progress: "→", cancelled: "×", pending: "○" }[it.status] || "○";
          return `<div class="todo-item ${it.status}"><span class="todo-marker">${marker}</span><span>${esc(it.content)}</span></div>`;
        })
        .join("");
    return wrap;
  }

  planNode(planText) {
    const wrap = document.createElement("div");
    wrap.className = "plan-card";
    wrap.innerHTML = `<h4>Plan — awaiting your decision</h4><pre>${esc(planText)}</pre>
      <div class="plan-actions">
        <button class="btn btn-primary" data-plan="1">Approve</button>
        <button class="btn btn-danger" data-plan="0">Reject</button>
      </div>`;
    wrap.querySelectorAll("[data-plan]").forEach((b) => {
      b.addEventListener("click", async () => {
        await api.post(`/api/sessions/${this.state.currentSession}/plan`, { approved: b.dataset.plan === "1" });
      });
    });
    return wrap;
  }

  questionNode(ev) {
    const wrap = document.createElement("div");
    wrap.className = "question-card";
    const opts = (ev.options || [])
      .map((o) => `<button data-opt="${esc(o)}">${esc(o)}</button>`)
      .join("");
    wrap.innerHTML = `<div class="q-text">${esc(ev.question || "")}</div>
      ${opts ? `<div class="q-options">${opts}</div>` : ""}
      <div class="q-actions" style="margin-top:9px;display:flex;gap:8px">
        <input type="text" id="q-input-${esc(ev.call_id)}" placeholder="Your answer…" style="flex:1;border:1px solid var(--line-2);border-radius:8px;padding:8px 11px;background:var(--bg);color:var(--ink)">
        <button class="btn btn-primary" data-send-q>Send</button>
      </div>`;
    const send = async (val) => {
      await api.post(`/api/sessions/${this.state.currentSession}/answer`, {
        question_id: ev.call_id,
        answer: val,
      });
    };
    wrap.querySelectorAll("[data-opt]").forEach((b) => b.addEventListener("click", () => send(b.dataset.opt)));
    const btn = wrap.querySelector("[data-send-q]");
    const inp = wrap.querySelector(`#q-input-${ev.call_id}`);
    if (btn && inp) {
      btn.addEventListener("click", () => { if (inp.value.trim()) send(inp.value.trim()); });
      inp.addEventListener("keydown", (e) => { if (e.key === "Enter" && inp.value.trim()) send(inp.value.trim()); });
    }
    return wrap;
  }

  answerNode(ev) {
    return this.noteNode(`↩ ${ev.answer || ""}`);
  }

  errorNode(text) {
    const wrap = document.createElement("div");
    wrap.className = "error-card";
    wrap.innerHTML = `<b>error</b> — ${esc(text)}`;
    return wrap;
  }

  noteNode(text) {
    const wrap = document.createElement("div");
    wrap.className = "usage-pills";
    wrap.innerHTML = `<span class="usage-pill">${esc(text)}</span>`;
    return wrap;
  }

  usageNode(ev) {
    const wrap = document.createElement("div");
    wrap.className = "usage-pills";
    const fmt = (n) => (n >= 1000 ? (n / 1000).toFixed(1) + "k" : String(n));
    wrap.innerHTML = `
      <span class="usage-pill"><b>${fmt(ev.input_tokens || 0)}</b> in</span>
      <span class="usage-pill"><b>${fmt(ev.output_tokens || 0)}</b> out</span>
      <span class="usage-pill"><b>${((ev.duration_ms || 0) / 1000).toFixed(1)}s</b></span>`;
    return wrap;
  }

  deliverNode(ev) {
    const wrap = document.createElement("div");
    wrap.className = "deliver-card";
    wrap.innerHTML = `<h4>deliverables</h4><ul>${(ev.files || []).map((f) => `<li>${esc(f)}</li>`).join("")}</ul>${
      ev.note ? `<div style="font-size:12px;color:var(--ink-3);margin-top:6px">${esc(ev.note)}</div>` : ""
    }`;
    return wrap;
  }

  showApprovalCard(ev) {
    $("#approval-card").hidden = false;
    $("#approval-body").innerHTML = `
      <div><b>${esc(ev.name)}</b> wants to run.</div>
      <div class="tool-args-json">${esc(ev.args || "{}")}</div>`;
    $("#approval-allow").focus();
  }

  async approvePending(ok) {
    const p = this.state.pendingApproval;
    if (!p) return;
    await api.post(`/api/sessions/${this.state.currentSession}/approve`, {
      call_id: p.call_id,
      approved: ok,
    });
  }

  renderAttachRail() {
    const rail = $("#attach-rail");
    const atts = this.state.attachments;
    rail.hidden = !atts.length;
    rail.innerHTML = atts
      .map(
        (a, i) =>
          `<span class="attach-chip">${a.data_url ? `<img src="${a.data_url}">` : "📄"} ${esc(a.name)} <span class="rm" data-rm="${i}">×</span></span>`
      )
      .join("");
    rail.querySelectorAll("[data-rm]").forEach((b) =>
      b.addEventListener("click", () => {
        this.state.attachments.splice(Number(b.dataset.rm), 1);
        this.renderAttachRail();
      })
    );
  }

  renderTrajectory() {
    const body = $("#traj-body");
    const rows = [];
    for (const ev of this.state.events) {
      const time = new Date(ev.ts).toLocaleTimeString();
      let detail = "";
      switch (ev.kind) {
        case "user": detail = ev.text || ""; break;
        case "assistant": detail = mdToPlain(ev.text || "", 220); break;
        case "reasoning": detail = mdToPlain(ev.text || "", 140); break;
        case "tool_call": detail = `${ev.name}(${(ev.args || "").slice(0, 120)})`; break;
        case "tool_result": detail = `${ev.ok ? "ok" : "err"} · ${(ev.output || "").slice(0, 160)}`; break;
        case "todo": detail = (ev.items || []).map((i) => `[${i.status}] ${i.content}`).join(" | "); break;
        case "error": detail = ev.text || ""; break;
        case "usage": detail = `${ev.input_tokens || 0} in / ${ev.output_tokens || 0} out · ${ev.duration_ms}ms`; break;
        case "title": detail = ev.title || ""; break;
        case "plan": detail = (ev.text || "").slice(0, 200); break;
        case "deliverable": detail = (ev.files || []).join(", "); break;
        default: detail = "";
      }
      if (detail === "" && !["user", "assistant", "tool_call", "tool_result", "error", "usage", "plan", "todo"].includes(ev.kind)) continue;
      rows.push(
        `<tr><td class="mono" style="white-space:nowrap">${time}</td><td><span class="traj-kind k-${esc(ev.kind)}">${esc(ev.kind)}</span></td><td class="traj-detail">${esc(detail)}</td></tr>`
      );
    }
    body.innerHTML = rows.join("") || `<tr><td colspan="3" style="color:var(--ink-3)">no events yet</td></tr>`;
  }

  scrollBottom(smooth = true) {
    const body = $("#conv-body");
    body.scrollTo({ top: body.scrollHeight, behavior: smooth ? "smooth" : "auto" });
  }
}
