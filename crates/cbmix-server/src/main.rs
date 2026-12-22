//! cbmix server binary.
//!
//! - Embeds the red/white/black web UI (no npm, no bundler).
//! - Serves the JSON API from `api.rs` plus one SSE stream per session.
//! - Launch-token auth: the server prints a URL containing `?token=…`;
//!   without a token query/header, API calls return 401.
//!
//! Usage:
//!   cbmix                 # serve on 127.0.0.1:3080 with a fresh token
//!   cbmix --port 4000
//!   cbmix --host 0.0.0.0  # expose on the network (token still required)
//!   cbmix --token <secret>
//!   cbmix --no-token      # local-only convenience
//!   cbmix --version

mod api;
mod pkgserve;

use axum::routing::{get, post, put};
use axum::Router;
use cbmix_core::agent::AgentState;
use cbmix_core::session::{Attachment, SessionStore};
use cbmix_core::settings::{CredentialStore, SettingsStore};
use cbmix_core::util::{launch_token_path, random_token, write_file_atomic};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub agent: AgentState,
    pub store: Arc<SessionStore>,
    pub settings: Arc<SettingsStore>,
    pub credentials: Arc<CredentialStore>,
    pub attachments: Mutex<HashMap<String, Attachment>>,
    pub token: Option<String>,
    pub started_at: i64,
}

/* ------------------------------ static UI --------------------------------- */

struct StaticFile {
    path: &'static str,
    mime: &'static str,
    body: &'static [u8],
}

macro_rules! embed_ui {
    ($($route:expr => $mime:expr, $file:literal);+ $(;)?) => {
        &[
            $(StaticFile {
                path: $route,
                mime: $mime,
                body: include_bytes!(concat!("../../../ui/", $file)),
            }),+
        ]
    };
}

static STATIC_FILES: &[StaticFile] = embed_ui! {
    "/" => "text/html; charset=utf-8", "index.html";
    "/index.html" => "text/html; charset=utf-8", "index.html";
    "/css/app.css" => "text/css; charset=utf-8", "css/app.css";
    "/js/api.js" => "text/javascript; charset=utf-8", "js/api.js";
    "/js/app.js" => "text/javascript; charset=utf-8", "js/app.js";
    "/js/chat.js" => "text/javascript; charset=utf-8", "js/chat.js";
    "/js/settings.js" => "text/javascript; charset=utf-8", "js/settings.js";
    "/js/panels.js" => "text/javascript; charset=utf-8", "js/panels.js";
    "/js/md.js" => "text/javascript; charset=utf-8", "js/md.js";
    "/js/hl.js" => "text/javascript; charset=utf-8", "js/hl.js";
    "/js/i18n.js" => "text/javascript; charset=utf-8", "js/i18n.js";
    "/assets/logo.svg" => "image/svg+xml", "assets/logo.svg"
};

fn serve_static(route: &str) -> axum::response::Response {
    match STATIC_FILES.iter().find(|f| f.path == route) {
        Some(f) => ([(axum::http::header::CONTENT_TYPE, f.mime)], f.body).into_response(),
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

async fn static_handler(axum::extract::Path(path): axum::extract::Path<String>) -> axum::response::Response {
    let route = if path.is_empty() { "/".to_string() } else { format!("/{}", path) };
    serve_static(&route)
}

/// Fallback for routes without path params (e.g. /js/*.js).
async fn static_fallback(uri: axum::http::Uri) -> axum::response::Response {
    serve_static(uri.path())
}

use axum::response::IntoResponse;

/* --------------------------------- auth ----------------------------------- */

async fn auth_middleware(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::RawQuery(q): axum::extract::RawQuery,
    req: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let Some(token) = &state.token else {
        return next.run(req).await;
    };
    let header_ok = req
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|v| v == format!("Bearer {}", token))
        .unwrap_or(false);
    let query_ok = q
        .as_deref()
        .map(|qq| qq.split('&').any(|kv| kv == format!("token={}", token)))
        .unwrap_or(false);
    if header_ok || query_ok {
        next.run(req).await
    } else {
        (
            axum::http::StatusCode::UNAUTHORIZED,
            axum::Json(json!({"error": "launch token required — open cbmix from the URL printed by the server"})),
        )
            .into_response()
    }
}

/* -------------------------------- router ---------------------------------- */

fn router(state: Arc<AppState>) -> Router {
    // api/connect is reachable both with and without the /api prefix; the
    // browser client posts to /connect after reading ?token=.
    let api = Router::new()
        .route("/api/health", get(api::health))
        .route("/api/version", get(api::version))
        .route("/api/settings", get(api::get_settings).patch(api::patch_settings))
        .route("/api/providers", get(api::list_providers))
        .route("/api/providers/{id}/key", put(api::set_key).delete(api::unset_key))
        .route("/api/providers/{id}/models", get(api::provider_models))
        .route("/api/models", get(api::models_catalog))
        .route("/api/sessions", post(api::create_session).get(api::list_sessions))
        .route(
            "/api/sessions/{id}",
            get(api::get_session)
                .patch(api::patch_session)
                .delete(api::delete_session),
        )
        .route("/api/sessions/{id}/fork", post(api::fork_session))
        .route("/api/sessions/{id}/prompt", post(api::prompt))
        .route("/api/sessions/{id}/stop", post(api::stop))
        .route("/api/sessions/{id}/approve", post(api::approve))
        .route("/api/sessions/{id}/answer", post(api::answer))
        .route("/api/sessions/{id}/plan", post(api::plan_decision))
        .route("/api/sessions/{id}/stream", get(api::stream))
        .route("/api/sessions/{id}/export", get(api::export_session))
        .route("/api/files", get(api::list_files))
        .route("/api/file", get(api::read_file))
        .route("/api/terminal", post(api::terminal))
        .route("/api/upload", post(api::upload))
        .route("/api/attachments/{id}", get(api::attachment_bytes))
        .route("/api/skills", get(api::list_skills))
        .route("/api/pkg/cbmix-ui/tokens", get(api::ui_theme_tokens))
        .route("/api/connect", post(api::connect))
        .route("/connect", post(api::connect))
        .layer(axum::middleware::from_fn_with_state(state.clone(), auth_middleware))
        .with_state(state);

    let app = Router::new()
        .route("/", get(|| async { serve_static("/") }))
        .route("/css/app.css", get(|| async { serve_static("/css/app.css") }))
        .route("/assets/logo.svg", get(|| async { serve_static("/assets/logo.svg") }))
        .merge(api);

    // any other path (e.g. /js/app.js) falls through to the static table
    app.fallback(get(static_fallback))
}

/* --------------------------------- main ----------------------------------- */

fn usage() {
    println!(
        "cbmix — provider-flexible AI agent workspace\n\n\
         USAGE:\n  cbmix [OPTIONS]\n\n\
         OPTIONS:\n\
         \x20 --host <addr>     bind address (default 127.0.0.1)\n\
         \x20 --port <n>        port (default 3080)\n\
         \x20 --token <secret>  use a fixed launch token instead of a random one\n\
         \x20 --no-token        disable launch-token auth (local only)\n\
         \x20 --workspace <dir> default workspace for new sessions\n\
         \x20 --version         print version\n\
         \x20 --help            this help"
    );
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 3080;
    let mut token: Option<String> = None;
    let mut no_token = false;
    let mut workspace: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--host" => {
                host = args.get(i + 1).cloned().unwrap_or(host);
                i += 1;
            }
            "--port" => {
                port = args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(port);
                i += 1;
            }
            "--token" => {
                token = args.get(i + 1).cloned();
                i += 1;
            }
            "--no-token" => no_token = true,
            "--workspace" => {
                workspace = args.get(i + 1).cloned();
                i += 1;
            }
            "--version" | "-V" => {
                println!("cbmix {}", cbmix_core::VERSION);
                return;
            }
            "--help" | "-h" => {
                usage();
                return;
            }
            other => {
                eprintln!("unknown argument: {}", other);
                usage();
                std::process::exit(2);
            }
        }
        i += 1;
    }

    if let Some(ws) = &workspace {
        if !std::path::Path::new(ws).is_dir() {
            eprintln!("workspace is not a directory: {}", ws);
            std::process::exit(2);
        }
        let _ = cbmix_core::settings::SettingsStore::new().patch(&json!({ "default_workspace": ws }));
    }

    let token = if no_token { None } else { Some(token.unwrap_or_else(|| random_token(18))) };
    if let Some(t) = &token {
        let _ = write_file_atomic(&launch_token_path(), t.as_bytes(), true);
    }

    let store = Arc::new(SessionStore::new());
    let settings = Arc::new(SettingsStore::new());
    let credentials = Arc::new(CredentialStore::new());
    let agent = AgentState::new(store.clone(), settings.clone(), credentials.clone());

    // auto-create + install the vendored Mozhi packages (mozhi-cb registry:
    // mzlib.vercel.app). Runs once per boot; failure is non-fatal.
    let vendor_root = pkgserve::ensure_packages(&cbmix_core::util::home_dir());
    match &vendor_root {
        Some(root) => println!("  packages: cbmix-agent, cbmix-ui installed from {}", root.display()),
        None => println!("  packages: vendored pkgs staged (mz not available — install skipped)"),
    }

    let state = Arc::new(AppState {
        agent,
        store,
        settings,
        credentials,
        attachments: Mutex::new(HashMap::new()),
        token,
        started_at: cbmix_core::util::now_ms(),
    });

    let app = router(state.clone());

    let addr = format!("{}:{}", host, port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("cannot bind {}: {}", addr, e);
            std::process::exit(1);
        });

    let base = format!("http://{}", addr);
    println!("cbmix v{} — AI agent workspace", cbmix_core::VERSION);
    println!("  UI:       {}{}", base, state.token.as_ref().map(|t| format!("/?token={}", t)).unwrap_or_default());
    if let Some(t) = &state.token {
        println!("  token:    {} (also in {:?})", t, launch_token_path());
        println!("  note:     open WITHOUT the token and you will see the 401 page");
    }
    println!("  mozhi:    {}", if cbmix_core::mozhi::is_available() { "interpreter found" } else { "interpreter not found (optional)" });
    println!("  home:     {}", cbmix_core::util::home_dir().display());
    println!("  Ctrl-C to stop.");

    axum::serve(listener, app).await.unwrap();
}
