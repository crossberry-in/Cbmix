//! Provider catalog. Every provider Cbmix can talk to is described here with
//! its wire protocol, default base URL, env var and signup link.
//!
//! Policy (per Cbmix product rules):
//! - ALL providers support signup (a `signup_url` is always present) and
//!   API-key connection.
//! - DeepSeek is signup-only: there is no login/OAuth activation for it and
//!   it is never auto-activated as the default provider — the user must
//!   connect it explicitly (signup ↗ or API key) in Settings → Models.
//! - Local gateways (`ollama`, `lmstudio`) need no key at all.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    OpenaiCompletions,
    AnthropicMessages,
    GoogleGenerativeAi,
}

impl Protocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Protocol::OpenaiCompletions => "openai-completions",
            Protocol::AnthropicMessages => "anthropic-messages",
            Protocol::GoogleGenerativeAi => "google-generative-ai",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub protocol: Protocol,
    pub base_url: &'static str,
    pub signup_url: &'static str,
    pub docs_url: &'static str,
    pub env_key: &'static str,
    pub default_models: &'static [&'static str],
    /// True for local gateways that run without any key.
    pub no_key_needed: bool,
    /// Ask the OpenAI-compatible endpoint to include usage in the stream.
    pub stream_usage: bool,
    pub notes: &'static str,
}

/// Static registry. Order = display order in Settings → Models.
pub static CATALOG: &[ProviderSpec] = &[
    ProviderSpec {
        id: "deepseek",
        display_name: "DeepSeek",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.deepseek.com/v1",
        signup_url: "https://platform.deepseek.com/signup",
        docs_url: "https://api-docs.deepseek.com",
        env_key: "DEEPSEEK_API_KEY",
        default_models: &["deepseek-chat", "deepseek-reasoner"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup only — no login/OAuth activation. Connect via signup or an API key; Cbmix never activates DeepSeek automatically.",
    },
    ProviderSpec {
        id: "openai",
        display_name: "OpenAI",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.openai.com/v1",
        signup_url: "https://platform.openai.com/signup",
        docs_url: "https://platform.openai.com/docs",
        env_key: "OPENAI_API_KEY",
        default_models: &["gpt-5.2", "gpt-5.1-codex", "gpt-5-mini", "gpt-4.1", "o4-mini"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "anthropic",
        display_name: "Anthropic",
        protocol: Protocol::AnthropicMessages,
        base_url: "https://api.anthropic.com",
        signup_url: "https://console.anthropic.com/signup",
        docs_url: "https://docs.anthropic.com",
        env_key: "ANTHROPIC_API_KEY",
        default_models: &["claude-sonnet-4-5", "claude-opus-4-6", "claude-haiku-4-5"],
        no_key_needed: false,
        stream_usage: false,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "google",
        display_name: "Google Gemini",
        protocol: Protocol::GoogleGenerativeAi,
        base_url: "https://generativelanguage.googleapis.com",
        signup_url: "https://aistudio.google.com/signup",
        docs_url: "https://ai.google.dev/gemini-api/docs",
        env_key: "GEMINI_API_KEY",
        default_models: &["gemini-2.5-pro", "gemini-2.5-flash", "gemini-2.5-flash-lite"],
        no_key_needed: false,
        stream_usage: false,
        notes: "Signup or API key (AI Studio key).",
    },
    ProviderSpec {
        id: "openrouter",
        display_name: "OpenRouter",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://openrouter.ai/api/v1",
        signup_url: "https://openrouter.ai/signup",
        docs_url: "https://openrouter.ai/docs",
        env_key: "OPENROUTER_API_KEY",
        default_models: &["openrouter/auto", "anthropic/claude-sonnet-4.5", "google/gemini-2.5-pro", "deepseek/deepseek-chat-v3.1"],
        no_key_needed: false,
        stream_usage: true,
        notes: "One key, hundreds of models. Signup or API key.",
    },
    ProviderSpec {
        id: "groq",
        display_name: "Groq",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.groq.com/openai/v1",
        signup_url: "https://console.groq.com/signup",
        docs_url: "https://console.groq.com/docs",
        env_key: "GROQ_API_KEY",
        default_models: &["llama-3.3-70b-versatile", "moonshotai/kimi-k2-instruct", "qwen/qwen3-32b"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key. Free tier available.",
    },
    ProviderSpec {
        id: "xai",
        display_name: "xAI Grok",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.x.ai/v1",
        signup_url: "https://console.x.ai/signup",
        docs_url: "https://docs.x.ai",
        env_key: "XAI_API_KEY",
        default_models: &["grok-4", "grok-4-fast", "grok-code-fast-1"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "mistral",
        display_name: "Mistral AI",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.mistral.ai/v1",
        signup_url: "https://console.mistral.ai/signup",
        docs_url: "https://docs.mistral.ai",
        env_key: "MISTRAL_API_KEY",
        default_models: &["mistral-large-latest", "mistral-medium-latest", "codestral-latest"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "glm",
        display_name: "Z.ai GLM",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.z.ai/api/paas/v4",
        signup_url: "https://z.ai/model-api",
        docs_url: "https://docs.z.ai",
        env_key: "GLM_API_KEY",
        default_models: &["glm-4.6", "glm-4.5-air", "glm-4.5-flash"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "moonshot",
        display_name: "Moonshot Kimi",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.moonshot.ai/v1",
        signup_url: "https://platform.moonshot.ai/console/signup",
        docs_url: "https://platform.moonshot.ai/docs",
        env_key: "MOONSHOT_API_KEY",
        default_models: &["kimi-k2-0905-preview", "kimi-k2-turbo-preview", "moonshot-v1-128k"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "together",
        display_name: "Together AI",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.together.xyz/v1",
        signup_url: "https://api.together.ai/signup",
        docs_url: "https://docs.together.ai",
        env_key: "TOGETHER_API_KEY",
        default_models: &["deepseek-ai/DeepSeek-V3", "Qwen/Qwen3-235B-A22B", "meta-llama/Llama-4-Maverick-17B-128E-Instruct-FP8"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "fireworks",
        display_name: "Fireworks AI",
        protocol: Protocol::OpenaiCompletions,
        base_url: "https://api.fireworks.ai/inference/v1",
        signup_url: "https://fireworks.ai/account/signup",
        docs_url: "https://docs.fireworks.ai",
        env_key: "FIREWORKS_API_KEY",
        default_models: &["accounts/fireworks/models/deepseek-v3", "accounts/fireworks/models/kimi-k2-instruct"],
        no_key_needed: false,
        stream_usage: true,
        notes: "Signup or API key.",
    },
    ProviderSpec {
        id: "ollama",
        display_name: "Ollama (local)",
        protocol: Protocol::OpenaiCompletions,
        base_url: "http://127.0.0.1:11434/v1",
        signup_url: "https://ollama.com/download",
        docs_url: "https://github.com/ollama/ollama/docs",
        env_key: "OLLAMA_API_KEY",
        default_models: &["qwen3", "deepseek-r1", "llama4", "gemma3"],
        no_key_needed: true,
        stream_usage: false,
        notes: "Local, no key needed. Install models with `ollama pull`.",
    },
    ProviderSpec {
        id: "lmstudio",
        display_name: "LM Studio (local)",
        protocol: Protocol::OpenaiCompletions,
        base_url: "http://127.0.0.1:1234/v1",
        signup_url: "https://lmstudio.ai/download",
        docs_url: "https://lmstudio.ai/docs",
        env_key: "LMSTUDIO_API_KEY",
        default_models: &["local-model"],
        no_key_needed: true,
        stream_usage: false,
        notes: "Local, no key needed. Start the LM Studio server first.",
    },
];

/// Look up a provider by id.
pub fn find(id: &str) -> Option<&'static ProviderSpec> {
    CATALOG.iter().find(|p| p.id == id)
}

/// True when the provider's env var (e.g. DEEPSEEK_API_KEY) is set in the
/// process environment — a cheap way to offer keys without storing them.
pub fn env_key_present(p: &ProviderSpec) -> bool {
    std::env::var(p.env_key)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_integrity() {
        // unique ids
        let mut ids: Vec<&str> = CATALOG.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
        // every provider has signup + docs + env key
        for p in CATALOG {
            assert!(!p.signup_url.is_empty(), "{} missing signup", p.id);
            assert!(p.signup_url.starts_with("https://"), "{} signup not https", p.id);
            assert!(!p.docs_url.is_empty());
            assert!(!p.env_key.is_empty());
            assert!(!p.default_models.is_empty());
        }
    }

    #[test]
    fn deepseek_is_signup_only() {
        let d = find("deepseek").unwrap();
        assert!(d.signup_url.contains("signup"));
        assert!(d.notes.contains("Signup only"));
        assert!(!d.no_key_needed);
    }

    #[test]
    fn local_gateways_need_no_key() {
        for id in ["ollama", "lmstudio"] {
            assert!(find(id).unwrap().no_key_needed);
        }
    }

    #[test]
    fn protocols_cover_catalog() {
        for p in CATALOG {
            assert!(!p.protocol.as_str().is_empty());
        }
    }
}
