// api.js — HTTP + SSE client for the cbmix server.

function baseUrl() {
  return "";
}

function tokenFromUrl() {
  const q = new URLSearchParams(location.search);
  const t = q.get("token");
  if (t) {
    localStorage.setItem("cbmix_token", t);
    // clean the address bar
    history.replaceState(null, "", location.pathname);
  }
  return localStorage.getItem("cbmix_token") || "";
}

export const TOKEN = tokenFromUrl();

async function handle(res) {
  if (res.status === 401) {
    const err = new Error("unauthorized");
    err.unauthorized = true;
    throw err;
  }
  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const data = await res.json();
      if (data.error) msg = data.error;
    } catch {}
    const err = new Error(msg);
    err.status = res.status;
    throw err;
  }
  const ct = res.headers.get("content-type") || "";
  if (ct.includes("application/json")) return res.json();
  return res.text();
}

async function req(path, opts = {}) {
  const headers = Object.assign({}, opts.headers || {});
  if (TOKEN) headers["Authorization"] = "Bearer " + TOKEN;
  if (opts.body && !(opts.body instanceof Blob) && typeof opts.body === "object") {
    headers["Content-Type"] = "application/json";
    opts = Object.assign({}, opts, { body: JSON.stringify(opts.body) });
  }
  const res = await fetch(baseUrl() + path, Object.assign({}, opts, { headers }));
  return handle(res);
}

export const api = {
  get: (p) => req(p),
  post: (p, body) => req(p, { method: "POST", body: body || {} }),
  patch: (p, body) => req(p, { method: "PATCH", body: body || {} }),
  put: (p, body) => req(p, { method: "PUT", body: body || {} }),
  del: (p) => req(p, { method: "DELETE" }),

  // raw text download
  async download(path, filename) {
    const headers = TOKEN ? { Authorization: "Bearer " + TOKEN } : {};
    const res = await fetch(baseUrl() + path, { headers });
    if (!res.ok) throw new Error("download failed");
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 4000);
  },

  async upload(file) {
    const headers = {};
    if (TOKEN) headers["Authorization"] = "Bearer " + TOKEN;
    const res = await fetch(
      `/api/upload?name=${encodeURIComponent(file.name)}`,
      { method: "POST", headers, body: file }
    );
    return handle(res);
  },

  // SSE: EventSource cannot set headers, so the token rides the query.
  sessionStream(id, handlers) {
    const url = `/api/sessions/${id}/stream` + (TOKEN ? `?token=${encodeURIComponent(TOKEN)}` : "");
    const es = new EventSource(url);
    const close = () => es.close();
    es.addEventListener("snapshot", (e) => handlers.onSnapshot && handlers.onSnapshot(JSON.parse(e.data)));
    es.onerror = () => {
      if (es.readyState === EventSource.CLOSED) {
        handlers.onError && handlers.onError();
      }
    };
    // every other event kind arrives as its own SSE event name
    const kinds = [
      "user", "assistant", "reasoning", "tool_call", "tool_result", "todo",
      "title", "model", "approval_request", "approval_response", "question",
      "answer", "plan", "plan_decision", "error", "usage", "deliverable",
      "status", "delta", "reasoning_delta", "stopped", "system",
    ];
    for (const k of kinds) {
      es.addEventListener(k, (e) => handlers.onEvent && handlers.onEvent(k, JSON.parse(e.data)));
    }
    return { close };
  },

  connect(token) {
    return api.post("/connect", { token });
  },
};
