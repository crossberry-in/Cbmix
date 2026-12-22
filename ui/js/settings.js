// settings.js — settings overlay: Models / General / Appearance / Shortcuts / About.
import { api } from "./api.js";
import { t, setLanguage, applyStatic } from "./i18n.js";
import { toast, esc, refreshProvidersAndSettings, updatePermissionChip } from "./app.js";

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];

export class SettingsController {
  constructor(state) {
    this.state = state;
    this.section = "models";
    this.openCards = new Set();
  }

  init() {
    $$(".snav").forEach((b) =>
      b.addEventListener("click", () => {
        $$(".snav").forEach((x) => x.classList.remove("active"));
        b.classList.add("active");
        this.section = b.dataset.sec;
        this.render();
      })
    );
  }

  open(section) {
    $("#settings-overlay").hidden = false;
    if (section) {
      this.section = section;
      $$(".snav").forEach((x) => x.classList.toggle("active", x.dataset.sec === section));
    }
    this.render();
  }

  close() {
    $("#settings-overlay").hidden = true;
    refreshProvidersAndSettings();
  }

  async render() {
    const body = $("#settings-body");
    switch (this.section) {
      case "models": return this.renderModels(body);
      case "general": return this.renderGeneral(body);
      case "appearance": return this.renderAppearance(body);
      case "shortcuts": return this.renderShortcuts(body);
      case "about": return this.renderAbout(body);
    }
  }

  /* ------------------------------- models ------------------------------ */
  async renderModels(body) {
    const data = await api.get("/api/providers");
    this.state.providers = data.providers;
    const s = this.state.settings;
    const defaultText = s.default_model.provider
      ? `${s.default_model.model} <span style="color:var(--ink-3)">via</span> ${s.default_model.provider}`
      : "—";

    body.innerHTML = `
      <h2>${esc(t("sec_models"))}</h2>
      <div class="sec-sub">${esc(t("models_sub"))}</div>

      <div class="set-row">
        <div class="lab"><b>${esc(t("set_default_model"))}</b><span>${esc(t("default_model_sub"))}</span></div>
        <div style="font-family:var(--mono);font-size:13px;color:var(--red)">${defaultText}</div>
      </div>

      <div class="provider-grid" id="provider-grid"></div>`;
    applyStatic(body);

    const grid = $("#provider-grid");
    for (const p of data.providers) {
      const card = document.createElement("div");
      card.className = "provider-card" + (p.configured || p.env_present ? " configured" : "");
      card.innerHTML = `
        <div class="pc-head">
          <span class="pc-icon">${esc(p.display_name.slice(0, 2))}</span>
          <div>
            <div class="pc-name">${esc(p.display_name)}</div>
            <div class="pc-sub"><span class="protocol-badge">${esc(p.protocol)}</span>${p.no_key_needed ? esc(t("no_key_needed")) : esc(p.env_key)}</div>
          </div>
          <div class="pc-status">
            ${p.configured ? `<span class="configured-tag">✓ ${esc(t("configured"))}</span>`
              : p.env_present ? esc(t("env_detected"))
              : p.no_key_needed ? esc(t("no_key_needed"))
              : esc(t("not_configured"))}
          </div>
        </div>
        <div class="pc-body">
          <div class="pc-note">${esc(p.notes || "")}</div>
          <div class="row">
            <input type="password" class="key-input" placeholder="${esc(t("api_key_ph"))}" autocomplete="off">
            <button class="btn btn-primary btn-sm save-key">${esc(t("save"))}</button>
            <button class="btn btn-ghost btn-sm clear-key">${esc(t("clear"))}</button>
            ${p.signup_url ? `<a class="btn btn-ghost btn-sm" href="${esc(p.signup_url)}" target="_blank" rel="noopener">${esc(t("signup"))} ↗</a>` : ""}
          </div>
          <div class="row">
            <input type="text" class="base-input" placeholder="${esc(t("base_url"))} (${esc(p.base_url)})" value="${esc(p.base_url_override || "")}">
            <button class="btn btn-ghost btn-sm save-base">${esc(t("save"))}</button>
          </div>
          <div class="model-chips">
            ${(p.default_models || []).map((m) => `<button class="model-chip" data-model="${esc(m)}">${esc(m)}</button>`).join("")}
          </div>
          <div class="row">
            <button class="btn btn-ghost btn-sm fetch-models">${esc(t("fetch_models"))}</button>
          </div>
          <div class="fetched-list" hidden></div>
        </div>`;

      // restore open state
      if (this.openCards.has(p.id)) card.classList.add("open");
      card.querySelector(".pc-head").addEventListener("click", () => {
        card.classList.toggle("open");
        if (card.classList.contains("open")) this.openCards.add(p.id);
        else this.openCards.delete(p.id);
      });

      const saveKey = async () => {
        const key = card.querySelector(".key-input").value.trim();
        const base = card.querySelector(".base-input").value.trim();
        await api.put(`/api/providers/${p.id}/key`, { api_key: key, base_url: base || null });
        toast(t("key_saved"));
        this.render();
      };
      card.querySelector(".save-key").addEventListener("click", saveKey);
      card.querySelector(".key-input").addEventListener("keydown", (e) => { if (e.key === "Enter") saveKey(); });
      card.querySelector(".clear-key").addEventListener("click", async () => {
        await api.del(`/api/providers/${p.id}/key`);
        toast(t("key_cleared"));
        this.render();
      });
      card.querySelector(".save-base").addEventListener("click", async () => {
        const base = card.querySelector(".base-input").value.trim();
        await api.put(`/api/providers/${p.id}/key`, { api_key: "", base_url: base || null });
        toast(t("settings_saved"));
        this.render();
      });
      card.querySelectorAll("[data-model]").forEach((b) =>
        b.addEventListener("click", async () => {
          const model = b.dataset.model;
          await api.patch("/api/settings", { default_model: { provider: p.id, model } });
          this.state.settings = await api.get("/api/settings");
          toast(`${model} → default`);
          this.render();
        })
      );
      card.querySelector(".fetch-models").addEventListener("click", async (e) => {
        const btn = e.target;
        btn.textContent = "…";
        try {
          const res = await api.get(`/api/providers/${p.id}/models`);
          const list = card.querySelector(".fetched-list");
          list.hidden = false;
          list.innerHTML = res.models
            .slice(0, 60)
            .map((m) => `<button class="model-chip" data-model="${esc(m)}">${esc(m)}</button>`)
            .join("");
          list.querySelectorAll("[data-model]").forEach((b) =>
            b.addEventListener("click", async () => {
              await api.patch("/api/settings", { default_model: { provider: p.id, model: b.dataset.model } });
              this.state.settings = await api.get("/api/settings");
              toast(`${b.dataset.model} → default`);
            })
          );
        } catch (err) {
          toast("fetch failed: " + err.message, "error");
        }
        btn.textContent = t("fetch_models");
      });

      grid.appendChild(card);
    }
  }

  /* ------------------------------ general ------------------------------ */
  renderGeneral(body) {
    const s = this.state.settings;
    body.innerHTML = `
      <h2>${esc(t("sec_general"))}</h2>
      <div class="sec-sub">Language · composer · tools · permissions</div>

      <div class="set-row">
        <div class="lab"><b>${esc(t("set_language"))}</b><span>${esc(t("set_language_sub"))}</span></div>
        <select id="set-lang">
          <option value="en">English</option>
          <option value="zh">中文</option>
        </select>
      </div>

      <div class="set-row">
        <div class="lab"><b>${esc(t("set_enter"))}</b><span>${esc(t("set_enter_sub"))}</span></div>
        <select id="set-enter">
          <option value="send">Enter = send</option>
          <option value="newline">Enter = newline</option>
        </select>
      </div>

      <div class="set-row">
        <div class="lab"><b>${esc(t("set_workspace"))}</b><span>${esc(t("set_workspace_sub"))}</span></div>
        <input type="text" id="set-workspace" value="${esc(s.default_workspace || "")}" placeholder="/path/to/project">
      </div>

      <div class="set-row">
        <div class="lab"><b>${esc(t("set_permissions"))}</b><span>${esc(t("set_permissions_sub"))}</span></div>
        <select id="set-perm">
          <option value="read_only">${esc(t("perm_read_only"))}</option>
          <option value="workspace_write">${esc(t("perm_workspace_write"))}</option>
          <option value="auto">${esc(t("perm_auto"))}</option>
          <option value="danger_full_access">${esc(t("perm_danger"))}</option>
        </select>
      </div>

      ${this.toggleRow("set-websearch", t("set_websearch"), t("set_websearch_sub"), s.web_search_enabled)}
      ${this.toggleRow("set-todo", t("set_todo"), t("set_todo_sub"), s.todo_enabled)}
      ${this.toggleRow("set-mozhi", t("set_mozhi"), t("set_mozhi_sub"), s.mozhi_enabled)}
      ${this.toggleRow("set-plan", t("set_plan_default"), t("set_plan_default_sub"), s.plan_mode)}

      <div class="set-row">
        <div class="lab"><b>Data directory</b><span>Where sessions, keys and settings live</span></div>
        <span class="mono" style="font-size:12px;color:var(--ink-3)">${esc(this.state.version?.home || "~/.cbmix")}</span>
      </div>`;

    $("#set-lang").value = s.language || "en";
    $("#set-enter").value = s.enter_behavior || "send";
    $("#set-perm").value = s.permission_preset || "auto";

    $("#set-lang").addEventListener("change", async (e) => {
      this.state.settings = await api.patch("/api/settings", { language: e.target.value });
      setLanguage(e.target.value);
      applyStatic();
      toast(t("settings_saved"));
    });
    $("#set-enter").addEventListener("change", async (e) => {
      this.state.settings = await api.patch("/api/settings", { enter_behavior: e.target.value });
    });
    $("#set-perm").addEventListener("change", async (e) => {
      this.state.settings = await api.patch("/api/settings", { permission_preset: e.target.value });
      updatePermissionChip();
    });
    $("#set-workspace").addEventListener("change", async (e) => {
      this.state.settings = await api.patch("/api/settings", { default_workspace: e.target.value.trim() });
      toast(t("settings_saved"));
    });
    this.bindToggle("set-websearch", "web_search_enabled");
    this.bindToggle("set-todo", "todo_enabled");
    this.bindToggle("set-mozhi", "mozhi_enabled");
    this.bindToggle("set-plan", "plan_mode");
  }

  toggleRow(id, label, sub, on) {
    return `<div class="set-row">
      <div class="lab"><b>${esc(label)}</b><span>${esc(sub)}</span></div>
      <div class="toggle ${on ? "on" : ""}" id="${id}"></div>
    </div>`;
  }

  bindToggle(id, key) {
    const el = document.getElementById(id);
    if (!el) return;
    el.addEventListener("click", async () => {
      const next = !el.classList.contains("on");
      el.classList.toggle("on", next);
      this.state.settings = await api.patch("/api/settings", { [key]: next });
    });
  }

  /* ---------------------------- appearance ----------------------------- */
  renderAppearance(body) {
    const s = this.state.settings;
    body.innerHTML = `
      <h2>${esc(t("sec_appearance"))}</h2>
      <div class="sec-sub">${esc(t("theme_sub"))}</div>

      <div class="set-row">
        <div class="lab"><b>${esc(t("theme_label"))}</b><span>light · dark · system</span></div>
        <select id="set-theme">
          <option value="light">${esc(t("theme_light"))}</option>
          <option value="dark">${esc(t("theme_dark"))}</option>
          <option value="system">${esc(t("theme_system"))}</option>
        </select>
      </div>

      <div class="set-row">
        <div class="lab"><b>${esc(t("font_size"))}</b><span>${s.font_size || 14}px</span></div>
        <input type="range" id="set-font" min="12" max="18" value="${s.font_size || 14}">
      </div>`;

    $("#set-theme").value = s.theme || "system";
    $("#set-theme").addEventListener("change", async (e) => {
      this.state.settings = await api.patch("/api/settings", { theme: e.target.value });
      document.documentElement.dataset.theme = e.target.value === "dark" || (e.target.value === "system" && matchMedia("(prefers-color-scheme: dark)").matches) ? "dark" : "light";
    });
    $("#set-font").addEventListener("input", (e) => {
      document.documentElement.style.setProperty("--font-size", e.target.value + "px");
    });
    $("#set-font").addEventListener("change", async (e) => {
      this.state.settings = await api.patch("/api/settings", { font_size: Number(e.target.value) });
    });
  }

  /* ----------------------------- shortcuts ----------------------------- */
  renderShortcuts(body) {
    body.innerHTML = `
      <h2>${esc(t("sec_shortcuts"))}</h2>
      <div class="sec-sub">Same layout as the upstream harness</div>
      <table class="shortcuts-table">${$("#shortcuts-table").innerHTML}</table>`;
  }

  /* ------------------------------- about ------------------------------- */
  renderAbout(body) {
    const v = this.state.version || {};
    body.innerHTML = `
      <h2>${esc(t("sec_about"))}</h2>
      <div class="sec-sub">cbmix — agent workspace</div>
      <div class="logo-big"><svg viewBox="0 0 24 24" width="44" height="44"><path d="M12 2 3 7v10l9 5 9-5V7l-9-5zm0 4.2 5.2 2.9-5.2 2.9-5.2-2.9L12 6.2zM6 12.4l4.9 2.7v4.3L6 16.7v-4.3zm12 0v4.3l-4.9 2.7v-4.3L18 12.4z" fill="currentColor"/></svg></div>

      <div class="about-block"><h3>${esc(t("about_version"))}</h3>${esc(v.version || "?")} · ${esc(v.platform || "")}</div>
      <div class="about-block"><h3>${esc(t("about_home"))}</h3><span class="mono">${esc(v.home || "")}</span></div>
      <div class="about-block"><h3>${esc(t("about_mozhi"))}</h3>${
        v.mozhi?.available
          ? `available — ${esc(v.mozhi.version || "interpreter ready")}`
          : `not installed — <a href="https://github.com/crossberry-in/mozhi" target="_blank" rel="noopener">github.com/crossberry-in/mozhi</a>`
      }</div>
      <div class="about-block"><h3>${esc(t("about_upstream"))}</h3>${esc(t("about_upstream_body"))}</div>
      <div class="about-block"><h3>${esc(t("about_license"))}</h3>MIT — <a href="https://github.com/crossberry-in/Cbmix" target="_blank" rel="noopener">github.com/crossberry-in/Cbmix</a></div>`;
  }
}
