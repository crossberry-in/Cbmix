/* cbmix-core: agent engine for the Cbmix workspace.
 *
 * Cbmix is a provider-flexible AI agent workspace. This crate holds the
 * provider-neutral pieces: session persistence (append-only JSONL), the
 * multi-provider streaming LLM adapters, the agent tool set, the turn loop,
 * settings/credentials storage, skills and the Mozhi scripting bridge.
 */

pub mod agent;
pub mod catalog;
pub mod mozhi;
pub mod providers;
pub mod session;
pub mod settings;
pub mod skills;
pub mod tools;
pub mod util;

pub use agent::{AgentState, TurnOutput};
pub use session::{SessionHeader, SessionStore, SessionStoreError};
pub use settings::{AppSettings, CredentialStore};
pub use util::{now_ms, new_id, home_dir};

/// Crate version string, used by the server /about data.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
