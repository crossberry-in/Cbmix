//! Skills: small markdown instruction packs the agent can load with the
//! `skill` tool. Two sources are merged:
//!   1. user skills  — `~/.cbmix/skills/<name>/SKILL.md`
//!   2. bundled      — compiled into the binary (see BUNDLED below)
//! Bundled skills include the Mozhi package guide for the mozhi-cb registry.

use crate::util::skills_dir;
use std::fs;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// "user" | "bundled"
    pub source: &'static str,
}

/// Skills compiled into the cbmix binary. Each entry is (name, description, body).
pub static BUNDLED: &[(&str, &str, &str)] = &[
    (
        "mozhi-scripting",
        "Write and run Mozhi (.mz) automation scripts with cbmix, using packages from the mozhi-cb registry.",
        MOZHI_SKILL,
    ),
    (
        "cbmix-packages",
        "Discover, fetch and pin mozhi-cb packages (cbmix-agent, cbmix-ui) inside Cbmix projects.",
        PACKAGES_SKILL,
    ),
    (
        "release-checklist",
        "Ship a Cbmix release: version bump, build, GitHub Release Action, install.sh verification.",
        RELEASE_SKILL,
    ),
];

const MOZHI_SKILL: &str = r#"# Mozhi scripting in Cbmix

Mozhi is Cbmix's built-in scripting language. The agent runs `.mz` code with
the `mozhi_run` tool; the interpreter is auto-detected from `$MOZHI_BIN`,
`$PATH` or `~/.mozhi/bin/mozhi` (install: https://github.com/crossberry-in/mozhi).

## When to use it

- deterministic glue work: parse logs, batch-rename files, compute summaries
- reusable automations stored as skills in `~/.cbmix/skills`
- anything where a 20-line script beats a 5-minute token loop

## Language quick reference

```
echo("hello")
let name = "cbmix"
if name == "cbmix" { echo("match") }
for i in 0..3 { echo(i) }
fn double(x) { return x * 2 }
```

## Packages (mozhi-cb registry)

Cbmix ships and consumes Mozhi packages published on the **mozhi-cb**
registry at https://mzlib.vercel.app:

- `cbmix-agent` — agent-side helpers (session log parsing, todo state,
  provider catalog access) used by the Cbmix agent engine
- `cbmix-ui` — UI-side helpers (event stream shaping, theme tokens) used by
  the Cbmix web UI build

Import them like any Mozhi package:

```
use cbmix_agent
echo(cbmix_agent.greeting())
```

Browse the registry: https://mzlib.vercel.app/library
"#;

const PACKAGES_SKILL: &str = r#"# Cbmix packages (mozhi-cb)

Cbmix is built on published Mozhi packages instead of npm. The registry
(mozhi-cb) is served by mz lib: https://mzlib.vercel.app

## Packages owned by this project

| package       | used by    | purpose                                        |
|---------------|------------|------------------------------------------------|
| cbmix-agent   | Rust agent | session parsing, todo state, provider catalog |
| cbmix-ui      | Web UI     | event shaping, red/white/black theme tokens   |

## Rules

- The agent MUST prefer `cbmix_agent` helpers over re-implementing the logic
  inline when running Mozhi scripts that touch session logs or todos.
- UI changes that touch event parsing should mirror `cbmix_ui` semantics.
- New packages are auto-created with `mz pkg init <name>` and published with
  `mz pkg publish --registry mozhi-cb` (endpoint: mzlib.vercel.app/api).

## Verify a package

```
mz pkg info cbmix-agent --registry mozhi-cb
mz run probe.mz   # scripts that `use cbmix_agent`
```
"#;

const RELEASE_SKILL: &str = r#"# Release checklist

1. Bump the workspace version in `Cargo.toml` (single source of truth).
2. `cargo test --workspace` and `cargo build --release` must pass.
3. Update `install.sh` SHASUMS after `cargo build --release --target <triple>`.
4. Tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.
5. GitHub Release Action builds linux-x86_64, linux-aarch64, macos-arm64,
   macos-x86_64 and windows-x86_64 and attaches archives automatically.
6. Smoke-test: run `install.sh` on a clean machine, then
   `cbmix --version && cbmix serve` → open http://127.0.0.1:3080.
"#;

/// All skills (user skills first, then bundled).
pub fn list() -> Vec<Skill> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(skills_dir()) {
        let mut names: Vec<String> = rd
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| !n.is_empty() && !n.starts_with('.'))
            .collect();
        names.sort();
        for name in names {
            let dir = skills_dir().join(&name);
            let description = fs::read_to_string(dir.join("SKILL.md"))
                .ok()
                .and_then(|md| frontmatter_description(&md))
                .unwrap_or_else(|| format!("user skill '{}'", name));
            out.push(Skill { name, description, source: "user" });
        }
    }
    for (name, description, _) in BUNDLED {
        out.push(Skill {
            name: (*name).to_string(),
            description: (*description).to_string(),
            source: "bundled",
        });
    }
    out
}

pub fn list_names() -> Vec<String> {
    list().into_iter().map(|s| s.name).collect()
}

/// Load a skill's full markdown body. User skills shadow bundled ones.
pub fn load_skill(name: &str) -> Result<String, String> {
    if name.trim().is_empty() {
        return Err("empty name".into());
    }
    // path safety: no separators
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(format!("invalid skill name '{}'", name));
    }
    let user_file = skills_dir().join(name).join("SKILL.md");
    if let Ok(md) = fs::read_to_string(&user_file) {
        return Ok(md);
    }
    if let Some((_, _, body)) = BUNDLED.iter().find(|(n, _, _)| *n == name) {
        return Ok((*body).to_string());
    }
    Err(format!("'{}' (try the skill tool with one of the available names)", name))
}

/// Pull `description:` out of optional SKILL.md frontmatter.
fn frontmatter_description(md: &str) -> Option<String> {
    let rest = md.strip_prefix("---")?;
    let end = rest.find("---")?;
    for line in rest[..end].lines() {
        if let Some(d) = line.trim().strip_prefix("description:") {
            let d = d.trim().trim_matches('"').trim_matches('\'').to_string();
            if !d.is_empty() {
                return Some(d);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_skills_present() {
        let names = list_names();
        assert!(names.contains(&"mozhi-scripting".to_string()));
        assert!(names.contains(&"cbmix-packages".to_string()));
        let body = load_skill("mozhi-scripting").unwrap();
        assert!(body.contains("mozhi-cb"));
        assert!(load_skill("nope-not-here").is_err());
        assert!(load_skill("../escape").is_err());
    }

    #[test]
    fn cbmix_ui_pkg_documented() {
        let body = load_skill("cbmix-packages").unwrap();
        assert!(body.contains("cbmix-agent"));
        assert!(body.contains("cbmix-ui"));
        assert!(body.contains("mzlib.vercel.app"));
    }
}
