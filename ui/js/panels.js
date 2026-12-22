// panels.js — right sidebar: Files browser, Terminal, Guide.
import { api } from "./api.js";
import { t } from "./i18n.js";
import { esc, toast } from "./app.js";
import { highlight } from "./hl.js";

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];

export class PanelsController {
  constructor(state) {
    this.state = state;
    this.workspace = "";
    this.cwd = "";
    this.termHistory = [];
  }

  init() {
    // tabs
    $$(".rtab").forEach((b) =>
      b.addEventListener("click", () => {
        $$(".rtab").forEach((x) => x.classList.remove("active"));
        b.classList.add("active");
        const tab = b.dataset.rtab;
        $("#pane-files").hidden = tab !== "files";
        $("#pane-terminal").hidden = tab !== "terminal";
        $("#pane-guide").hidden = tab !== "guide";
        if (tab === "files") this.loadFiles(this.cwd);
        if (tab === "guide") this.renderGuide();
      })
    );
    $("#files-refresh").addEventListener("click", () => this.loadFiles(this.cwd));
    $("#term-input").addEventListener("keydown", async (e) => {
      if (e.key !== "Enter") return;
      const cmd = e.target.value.trim();
      if (!cmd) return;
      e.target.value = "";
      await this.runTerminal(cmd);
    });
    this.renderGuide();
  }

  toggle(force) {
    const app = $("#app");
    const rightbar = $("#rightbar");
    const show = force !== undefined ? force : app.dataset.rightbar !== "1";
    app.dataset.rightbar = show ? "1" : "0";
    rightbar.hidden = !show;
    localStorage.setItem("cbmix_rightbar", show ? "1" : "0");
    if (show) this.loadFiles(this.cwd);
  }

  setWorkspace(cwd) {
    this.workspace = cwd || "";
    this.cwd = "";
    $("#files-cwd").textContent = this.workspace;
    if (!$("#rightbar").hidden) this.loadFiles("");
  }

  async loadFiles(rel) {
    const list = $("#files-list");
    try {
      const params = new URLSearchParams();
      if (rel) params.set("path", rel);
      if (this.workspace) params.set("root", this.workspace);
      const data = await api.get(`/api/files?${params.toString()}`);
      this.cwd = rel;
      $("#files-cwd").textContent = rel ? `${this.workspace}/${rel}` : this.workspace;
      const rows = [];
      if (rel) {
        const up = rel.split("/").slice(0, -1).join("/");
        rows.push(`<div class="file-row" data-nav="${esc(up)}"><span class="f-icon">↰</span><span class="f-name">..</span></div>`);
      }
      for (const entry of data.entries) {
        const p = rel ? `${rel}/${entry.name}` : entry.name;
        const icon = entry.type === "dir" ? "▸" : "·";
        const size = entry.type === "file" ? formatSize(entry.size) : "";
        rows.push(
          `<div class="file-row ${entry.type}" data-nav="${esc(entry.type === "dir" ? p : "")}" data-open="${entry.type === "file" ? esc(p) : ""}">
            <span class="f-icon">${icon}</span>
            <span class="f-name">${esc(entry.name)}</span>
            <span class="f-size">${size}</span>
          </div>`
        );
      }
      list.innerHTML = rows.join("");
      list.querySelectorAll("[data-nav]").forEach((el) =>
        el.addEventListener("click", () => {
          if (el.dataset.nav !== undefined && el.dataset.nav !== null) {
            this.loadFiles(el.dataset.nav);
          }
        })
      );
      list.querySelectorAll("[data-open]").forEach((el) =>
        el.addEventListener("click", (e) => {
          if (el.dataset.open) this.openFile(el.dataset.open);
        })
      );
    } catch (e) {
      list.innerHTML = `<div style="padding:14px;color:var(--ink-3);font-size:12.5px">${esc(e.message)}</div>`;
    }
  }

  async openFile(rel) {
    try {
      const params = new URLSearchParams({ path: rel });
      if (this.workspace) params.set("root", this.workspace);
      const data = await api.get(`/api/file?${params.toString()}`);
      $("#file-view-path").textContent = `${this.workspace}/${rel}`;
      const pre = $("#file-view-pre");
      if (data.binary) {
        pre.textContent = `[binary file — ${data.size} bytes]`;
      } else {
        const lang = (rel.split(".").pop() || "").toLowerCase();
        pre.innerHTML = highlight(data.content, lang);
      }
      $("#file-overlay").hidden = false;
    } catch (e) {
      toast("open failed: " + e.message, "error");
    }
  }

  async runTerminal(cmd) {
    const log = $("#term-log");
    log.insertAdjacentHTML("beforeend", `<div class="cmd">${esc(cmd)}</div>`);
    try {
      const res = await api.post("/api/terminal", {
        command: cmd,
        root: this.workspace || undefined,
      });
      const out = (res.stdout || "") + (res.stderr ? `\n[stderr] ${res.stderr}` : "");
      log.insertAdjacentHTML(
        "beforeend",
        `<pre>${esc(out || "(no output)")}</pre><div class="cmd" style="color:var(--ink-3)">exit=${res.exit_code}</div>`
      );
    } catch (e) {
      log.insertAdjacentHTML("beforeend", `<pre style="color:#ff6672">${esc(e.message)}</pre>`);
    }
    log.scrollTop = log.scrollHeight;
  }

  renderGuide() {
    const pane = $("#guide-pane");
    pane.innerHTML = `
      <h3>${esc(t("guide_welcome"))}</h3>
      <p>${esc(t("guide_chat_body"))}</p>
      <h3>${esc(t("guide_providers"))}</h3>
      <p>${esc(t("guide_providers_body"))}</p>
      <h3>${esc(t("guide_files"))}</h3>
      <p>${esc(t("guide_files_body"))}</p>
      <h3>${esc(t("guide_terminal"))}</h3>
      <p>${esc(t("guide_terminal_body"))}</p>
      <h3>${esc(t("guide_shortcuts_hdr"))}</h3>
      <table class="shortcuts-table" id="guide-shortcuts"></table>
      <p style="margin-top:14px"><span class="kbd">/</span> ${esc("commands · @ files · attachments via 📎")}</p>`;
    // reuse shortcuts table content
    const src = $("#shortcuts-table");
    const dst = document.getElementById("guide-shortcuts");
    if (src && dst) dst.innerHTML = src.innerHTML;
  }
}

function formatSize(n) {
  if (n < 1024) return n + " B";
  if (n < 1024 * 1024) return (n / 1024).toFixed(1) + " KB";
  return (n / 1024 / 1024).toFixed(1) + " MB";
}
