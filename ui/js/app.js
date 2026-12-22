// app.js — boot, global state, layout, sidebar, shortcuts, theme.
import { api } from "./api.js";
import { t, setLanguage, applyStatic } from "./i18n.js";
import { ChatController } from "./chat.js";
import { SettingsController } from "./settings.js";
import { PanelsController } from "./panels.js";

export const state = {
  version: "",
  sessions: [],
  currentSession: null,
  settings: null,
  providers: [],
  events: [],            // events of the current session
  running: false,
  runningTools: {},      // call_id -> true
  pendingApproval: null, // {call_id, name, args}
  pendingQuestion: null,
  todos: [],
  stream: null,
  attachments: [],       // [{id,name,mime,size,data_url?}]
  filter: "",
};

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];

export function toast(msg, kind = "") {
  const zone = $("#toast-zone");
  const el = document.createElement("div");
  el.className = "toast " + kind;
  el.textContent = msg;
  zone.appendChild(el);
  setTimeout(() => el.remove(), 2600);
}

export function esc(s) {
  return String(s ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/* ------------------------------ theme ------------------------------ */
function applyTheme(theme) {
  const dark =
    theme === "dark" ||
    (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  applyPkgTokens(dark ? "dark" : "light");
}

// Palette is owned by the cbmix-ui Mozhi package (mozhi-cb registry). The
// server executes the package and serves it on /api/pkg/cbmix-ui/tokens;
// we map its tokens onto the CSS custom properties. Falls back to the
// stylesheet defaults when the endpoint is unavailable.
const PKG_VAR_MAP = {
  accent: "--red",
  accent_hover: "--red-strong",
  bg: "--bg",
  bg_soft: "--bg-2",
  bg_panel: "--panel",
  text: "--ink",
  text_muted: "--ink-3",
  border: "--line",
  danger: "--danger",
  ok: "--ok",
  warn: "--warn",
};

let pkgTokens = null;
async function loadPkgTokens() {
  try {
    const t = await api.get("/api/pkg/cbmix-ui/tokens");
    if (t && t.light && t.dark) pkgTokens = t;
  } catch {}
  applyPkgTokens(document.documentElement.dataset.theme === "dark" ? "dark" : "light");
}

export function applyPkgTokens(theme) {
  if (!pkgTokens) return;
  const set = pkgTokens[theme] || pkgTokens.light;
  const root = document.documentElement.style;
  for (const [token, cssVar] of Object.entries(PKG_VAR_MAP)) {
    if (set[token]) root.setProperty(cssVar, set[token]);
  }
  if (set.accent) {
    root.setProperty("--red-soft", `color-mix(in srgb, ${set.accent} 10%, transparent)`);
    root.setProperty("--red-ring", `color-mix(in srgb, ${set.accent} 45%, transparent)`);
  }
}

/* --------------------------- boot sequence -------------------------- */
const chat = new ChatController(state);
const settingsCtl = new SettingsController(state);
const panels = new PanelsController(state);

async function boot() {
  applyStatic();
  bindChrome();

  try {
    state.version = await api.get("/api/version");
    state.settings = await api.get("/api/settings");
  } catch (e) {
    if (e.unauthorized) {
      document.body.innerHTML =
        '<div style="display:flex;height:100vh;align-items:center;justify-content:center;color:#d81e2c;font-family:sans-serif">Open cbmix from the URL printed by the server (launch token required).</div>';
      return;
    }
    throw e;
  }

  setLanguage(state.settings.language || "en");
  applyTheme(state.settings.theme || "system");
  loadPkgTokens();
  document.documentElement.style.setProperty("--font-size", (state.settings.font_size || 14) + "px");
  $("#brand-version").textContent = "v" + state.version.version.split(".").slice(0, 2).join(".");

  await Promise.all([loadSessions(), loadProviders(), loadSettingsRefresh()]);
  panels.init();
  chat.init();
  settingsCtl.init();
  renderSessions();
  updateModelChip();

  // pick most recent session or open onboarding
  const onboardingSeen = localStorage.getItem("cbmix_onboarded") === "1";
  if (!onboardingSeen) {
    $("#onboarding-overlay").hidden = false;
  } else if (state.sessions.length) {
    await openSession(state.sessions[0].id);
  } else {
    newSession();
  }
}

async function loadSettingsRefresh() {
  state.settings = await api.get("/api/settings");
}

async function loadProviders() {
  const data = await api.get("/api/providers");
  state.providers = data.providers;
}

export async function refreshProvidersAndSettings() {
  await Promise.all([loadProviders(), loadSettingsRefresh()]);
  updateModelChip();
  updatePermissionChip();
}

/* ------------------------------ sessions ---------------------------- */
export async function loadSessions() {
  const data = await api.get("/api/sessions?archived=1");
  state.sessions = data.sessions;
}

export function renderSessions() {
  const list = $("#sessions-list");
  const filter = state.filter.toLowerCase();
  const sessions = state.sessions.filter((s) => {
    if (s.archived && !filter) return false;
    if (!filter) return true;
    return (s.title || "").toLowerCase().includes(filter);
  });
  const pinned = sessions.filter((s) => s.pinned);
  const others = sessions.filter((s) => !s.pinned);
  let html = "";
  const row = (s) => {
    const title = esc(s.title || t("untitled"));
    const cls = [
      "session-item",
      s.id === state.currentSession ? "active" : "",
      s.unread ? "unread" : "",
      state.running && s.id === state.currentSession ? "running" : "",
    ].join(" ");
    const pin = s.pinned ? '<span class="pinned-pin">●</span>' : "";
    return `<div class="${cls}" data-id="${s.id}">
      <span class="s-dot"></span>
      <span class="s-title">${title}</span>
      ${pin}
      <button class="icon-btn s-menu" data-id="${s.id}" title="…">
        <svg viewBox="0 0 24 24" width="13" height="13"><circle cx="5" cy="12" r="1.6" fill="currentColor"/><circle cx="12" cy="12" r="1.6" fill="currentColor"/><circle cx="19" cy="12" r="1.6" fill="currentColor"/></svg>
      </button>
    </div>`;
  };
  if (pinned.length) html += `<div class="group-label">${t("pinned")}</div>` + pinned.map(row).join("");
  if (others.length) html += `<div class="group-label">${t("earlier")}</div>` + others.map(row).join("");
  if (!html) html = `<div class="group-label">${t("no_sessions")}</div>`;
  list.innerHTML = html;

  list.querySelectorAll(".session-item").forEach((el) => {
    el.addEventListener("click", (ev) => {
      if (ev.target.closest(".s-menu")) return;
      openSession(el.dataset.id);
    });
    const menuBtn = el.querySelector(".s-menu");
    if (menuBtn) menuBtn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      sessionContextMenu(ev, el.dataset.id, el);
    });
  });
}

function sessionContextMenu(ev, id, anchorEl) {
  closeMenus();
  const s = state.sessions.find((x) => x.id === id);
  if (!s) return;
  const menu = document.createElement("div");
  menu.className = "menu";
  const rect = anchorEl.getBoundingClientRect();
  menu.style.left = rect.right + 8 + "px";
  menu.style.top = rect.top + "px";
  menu.style.position = "fixed";
  const item = (label, fn, cls = "") => {
    const b = document.createElement("button");
    b.textContent = label;
    if (cls) b.className = cls;
    b.addEventListener("click", async () => {
      menu.remove();
      await fn();
    });
    menu.appendChild(b);
  };
  item(t("rename"), () => renameSession(id));
  item(t("fork"), async () => {
    const h = await api.post(`/api/sessions/${id}/fork`);
    await loadSessions();
    renderSessions();
    openSession(h.id);
  });
  item(t("export_md"), () => api.download(`/api/sessions/${id}/export?format=markdown`, `cbmix-${id}.md`));
  item(t("archive"), async () => {
    await api.patch(`/api/sessions/${id}`, { archived: !s.archived });
    await loadSessions();
    renderSessions();
  });
  item(t("delete"), async () => {
    await api.del(`/api/sessions/${id}`);
    toast(t("session_deleted"));
    await loadSessions();
    renderSessions();
    if (state.currentSession === id) {
      if (state.sessions.length) openSession(state.sessions[0].id);
      else newSession();
    }
  }, "danger");
  document.body.appendChild(menu);
  const closer = (e) => {
    if (!menu.contains(e.target)) {
      menu.remove();
      document.removeEventListener("click", closer);
    }
  };
  setTimeout(() => document.addEventListener("click", closer), 10);
}

export async function openSession(id) {
  if (state.currentSession === id) return;
  chat.closeStream();
  state.currentSession = id;
  state.attachments = [];
  const data = await api.get(`/api/sessions/${id}`);
  state.events = data.events;
  state.todos = data.todos || [];
  $("#conv-title").textContent = data.header.title || t("untitled");
  $("#conv-title").dataset.id = id;
  if (data.header.unread) {
    await api.patch(`/api/sessions/${id}`, { unread: false });
    data.header.unread = false;
  }
  chat.renderAll();
  chat.attachStream();
  panels.setWorkspace(data.header.cwd);
  renderSessions();
  updateSessionChip(data.header);
}

function updateSessionChip(header) {
  const label = $("#chip-model-label");
  if (header.provider && header.model) {
    label.textContent = header.model;
  } else if (state.settings.default_model.model) {
    label.textContent = state.settings.default_model.model;
  } else {
    label.textContent = "—";
  }
}

export function updateModelChip() {
  const s = state.settings;
  if (!s) return;
  $("#chip-model-label").textContent = s.default_model.model || "—";
  const header = state.events?.header;
  if (header && header.model) $("#chip-model-label").textContent = header.model;
}

export function updatePermissionChip() {
  const el = $("#chip-permission-label");
  const map = {
    read_only: t("perm_read_only"),
    workspace_write: t("perm_workspace_write"),
    auto: t("perm_auto"),
    danger_full_access: t("perm_danger"),
  };
  el.textContent = (state.settings?.permission_preset || "auto").replace(/_/g, " ");
  el.title = map[state.settings?.permission_preset] || "";
}

export async function newSession() {
  const workspace = state.settings.default_workspace || undefined;
  const header = await api.post("/api/sessions", workspace ? { workspace } : {});
  await loadSessions();
  state.currentSession = null;
  await openSession(header.id);
  $("#composer-input").focus();
}

export async function renameSession(id) {
  const s = state.sessions.find((x) => x.id === id);
  const name = prompt(t("rename"), (s && s.title) || "");
  if (!name) return;
  await api.patch(`/api/sessions/${id}`, { title: name });
  await loadSessions();
  if (state.currentSession === id) $("#conv-title").textContent = name;
  renderSessions();
  toast(t("renamed"));
}

/* ------------------------------ chrome ------------------------------ */
function closeMenus() {
  $$(".menu").forEach((m) => {
    if (m.id !== "menu-session") m.remove();
  });
  const ms = $("#menu-session");
  if (ms) ms.hidden = true;
}

function bindChrome() {
  $("#btn-new-session").addEventListener("click", newSession);

  $("#session-search-input").addEventListener("input", (e) => {
    state.filter = e.target.value;
    renderSessions();
  });

  $("#sidebar-collapse").addEventListener("click", () => {
    const app = $("#app");
    app.dataset.collapsedSidebar = app.dataset.collapsedSidebar === "1" ? "0" : "1";
    localStorage.setItem("cbmix_sidebar", app.dataset.collapsedSidebar);
  });
  const savedSidebar = localStorage.getItem("cbmix_sidebar");
  if (savedSidebar) $("#app").dataset.collapsedSidebar = savedSidebar;

  $("#btn-settings").addEventListener("click", () => settingsCtl.open());
  $("#btn-shortcuts").addEventListener("click", () => $("#shortcuts-overlay").hidden = false);
  $("#shortcuts-close").addEventListener("click", () => $("#shortcuts-overlay").hidden = true);
  $("#settings-close").addEventListener("click", () => settingsCtl.close());

  $("#onboard-add-provider").addEventListener("click", async () => {
    localStorage.setItem("cbmix_onboarded", "1");
    $("#onboarding-overlay").hidden = true;
    settingsCtl.open("models");
  });
  $("#onboard-skip").addEventListener("click", () => {
    localStorage.setItem("cbmix_onboarded", "1");
    $("#onboarding-overlay").hidden = true;
    if (state.sessions.length) openSession(state.sessions[0].id);
    else newSession();
  });

  // session header menu
  $("#btn-session-menu").addEventListener("click", (e) => {
    e.stopPropagation();
    const m = $("#menu-session");
    m.hidden = !m.hidden;
    if (!m.hidden) {
      m.querySelectorAll("button").forEach((b) => {
        b.onclick = async () => {
          m.hidden = true;
          const id = state.currentSession;
          if (!id) return;
          const act = b.dataset.act;
          if (act === "rename") renameSession(id);
          if (act === "fork") {
            const h = await api.post(`/api/sessions/${id}/fork`);
            await loadSessions(); renderSessions(); openSession(h.id);
          }
          if (act === "export-md") api.download(`/api/sessions/${id}/export?format=markdown`, `cbmix-${id}.md`);
          if (act === "export-json") api.download(`/api/sessions/${id}/export?format=json`, `cbmix-${id}.json`);
          if (act === "archive") {
            const s = state.sessions.find((x) => x.id === id);
            await api.patch(`/api/sessions/${id}`, { archived: !s?.archived });
            await loadSessions(); renderSessions();
          }
          if (act === "delete") {
            await api.del(`/api/sessions/${id}`);
            toast(t("session_deleted"));
            await loadSessions(); renderSessions();
            if (state.sessions.length) openSession(state.sessions[0].id);
            else newSession();
          }
        };
      });
    }
  });

  document.addEventListener("click", (e) => {
    if (!e.target.closest(".menu-anchor")) closeMenus();
  });

  // view tabs
  $$(".conv-tab").forEach((b) =>
    b.addEventListener("click", () => {
      $$(".conv-tab").forEach((x) => x.classList.remove("active"));
      b.classList.add("active");
      const isChat = b.dataset.tab === "chat";
      $("#conv-body").hidden = !isChat;
      $("#composer-zone").hidden = !isChat;
      $("#trajectory").hidden = isChat;
      if (!isChat) chat.renderTrajectory();
    })
  );

  // rightbar toggle
  $("#btn-rightbar").addEventListener("click", () => panels.toggle());
  $("#rightbar-close").addEventListener("click", () => panels.toggle(false));

  // chips
  $("#chip-model").addEventListener("click", () => chat.openModelPopup());
  $("#chip-permission").addEventListener("click", async () => {
    const order = ["read_only", "workspace_write", "auto", "danger_full_access"];
    const cur = state.settings.permission_preset || "auto";
    const next = order[(order.indexOf(cur) + 1) % order.length];
    state.settings = await api.patch("/api/settings", { permission_preset: next });
    updatePermissionChip();
  });
  $("#chip-plan").addEventListener("click", async () => {
    const next = !(state.settings.plan_mode === true);
    state.settings = await api.patch("/api/settings", { plan_mode: next });
    $("#chip-plan").classList.toggle("active", next);
  });
  if (state.settings?.plan_mode) $("#chip-plan").classList.add("active");

  // rename on dblclick
  $("#conv-title").addEventListener("dblclick", () => {
    if (!state.currentSession) return;
    const el = $("#conv-title");
    const input = document.createElement("input");
    input.value = el.textContent;
    el.textContent = "";
    el.appendChild(input);
    input.focus();
    input.select();
    const commit = async () => {
      const name = input.value.trim();
      el.textContent = name || t("untitled");
      if (name) {
        await api.patch(`/api/sessions/${state.currentSession}`, { title: name });
        await loadSessions();
        renderSessions();
      }
    };
    input.addEventListener("blur", commit);
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") input.blur();
      if (e.key === "Escape") { input.value = el.dataset.old || ""; input.blur(); }
    });
  });

  // shortcuts overlay content
  renderShortcutsTable();

  // keyboard shortcuts
  document.addEventListener("keydown", (e) => {
    const mod = e.metaKey || e.ctrlKey;
    const targetIsInput = ["INPUT", "TEXTAREA"].includes(document.activeElement?.tagName);
    if (mod && e.key.toLowerCase() === "k") {
      e.preventDefault();
      $("#session-search-input").focus();
    } else if (mod && e.key.toLowerCase() === "n") {
      e.preventDefault();
      newSession();
    } else if (mod && e.key === ",") {
      e.preventDefault();
      settingsCtl.open();
    } else if (mod && e.key === "/") {
      e.preventDefault();
      panels.toggle();
    } else if (mod && e.key.toLowerCase() === "b") {
      e.preventDefault();
      $("#sidebar-collapse").click();
    } else if (e.key === "Escape") {
      const ov = $("#shortcuts-overlay");
      if (!ov.hidden) { ov.hidden = true; return; }
      if (!$("#file-overlay").hidden) { $("#file-overlay").hidden = true; return; }
      if (!$("#settings-overlay").hidden) { settingsCtl.close(); return; }
      chat.handleEscape(targetIsInput);
    } else if (e.key === "Enter" && state.pendingApproval) {
      e.preventDefault();
      chat.approvePending(true);
    }
  });

  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => {
    if ((state.settings?.theme || "system") === "system") applyTheme("system");
  });

  applyStatic();
}

const SHORTCUTS = [
  ["⌘/Ctrl + N", "New session"],
  ["⌘/Ctrl + K", "Search sessions"],
  ["⌘/Ctrl + ,", "Open settings"],
  ["⌘/Ctrl + B", "Toggle sidebar"],
  ["⌘/Ctrl + /", "Toggle right panel"],
  ["Enter (in approval)", "Allow tool call"],
  ["Esc", "Reject / close / stop"],
  ["Esc Esc", "Stop generation"],
  ["Shift+Enter", "Newline in composer"],
  ["/", "Slash commands in composer"],
];

function renderShortcutsTable() {
  const tbody = $("#shortcuts-table");
  tbody.innerHTML = SHORTCUTS.map(
    ([k, d]) => `<tr><td><span class="kbd">${k}</span></td><td>${esc(d)}</td></tr>`
  ).join("");
  const guideTable = document.getElementById("guide-shortcuts");
  if (guideTable) guideTable.innerHTML = tbody.innerHTML;
}

/* -------------------------------- boot ------------------------------- */
boot().catch((e) => {
  console.error(e);
  toast("boot failed: " + e.message, "error");
});
