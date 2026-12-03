//! LLM profile + config persistence.
//!
//! Stored at `<library_root>/litera.config.json`. The format is intentionally
//! plain so users can hand-edit it. **Secrets are not stored in the JSON.**
//! `api_key` is pushed to the OS keychain via [`crate::secret`] on save and
//! lazily pulled back on load — the JSON file only ever sees an empty string
//! for the api_key field, so accidentally syncing this file (WebDAV, dotfile
//! repo) cannot leak credentials.
//!
//! Old configs that pre-date this change still load: when we see a non-empty
//! api_key during load, we migrate it to the keychain on the fly and rewrite
//! the JSON without the secret. If the keychain isn't available (headless
//! Linux without Secret Service, broken DBus, etc.) we leave the key in JSON
//! and log a warning so the app remains usable.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Deserializer, Serialize};

mod persistence;
#[cfg(test)]
mod tests;

pub use persistence::{load_config, save_config};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProvider {
    #[default]
    Openai,
    Acp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmProfile {
    pub name: String,
    #[serde(default)]
    pub provider: LlmProvider,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acp_args: Vec<String>,
    pub chat_model: String,
    pub embed_model: Option<String>,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default)]
    pub thinking_mode: ThinkingMode,
    #[serde(default)]
    pub thinking_format: ThinkingFormat,
    #[serde(default)]
    pub reasoning_effort: ReasoningEffort,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingMode {
    #[default]
    Auto,
    Disabled,
    Enabled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingFormat {
    #[default]
    Auto,
    Thinking,
    EnableThinking,
    ChatTemplate,
    ReasoningEffort,
    Omit,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    #[default]
    Auto,
    Low,
    Medium,
    High,
}

fn default_max_tokens() -> u32 {
    1024
}
fn default_temperature() -> f32 {
    0.3
}

/// A per-task LLM binding. `profile` selects the endpoint+key+params, `model` optionally
/// overrides `profile.chat_model` — so one profile (one key) can serve many tasks with
/// different models without forcing the user to duplicate the profile.
///
/// On the wire the field accepts either the new object form `{ "profile": "x", "model": "y" }`
/// OR the legacy bare-string form `"x"` (treated as profile name with no model override) so
/// existing litera.config.json files keep working without a migration step.
#[derive(Debug, Clone, Serialize)]
pub struct TaskBinding {
    pub profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl<'de> Deserialize<'de> for TaskBinding {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Bare(String),
            Pair {
                profile: String,
                #[serde(default)]
                model: Option<String>,
            },
        }
        match Either::deserialize(d)? {
            Either::Bare(profile) => Ok(TaskBinding {
                profile,
                model: None,
            }),
            Either::Pair { profile, model } => Ok(TaskBinding { profile, model }),
        }
    }
}

// Preserve the on-disk format of existing profiles after removing the parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PdfMarkdownEngine {
    Local,
    #[default]
    MineruAgent,
    MineruPrecise,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PdfMarkdownConfig {
    #[serde(default)]
    pub engine: PdfMarkdownEngine,
    #[serde(default)]
    pub mineru_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObsidianConfig {
    #[serde(default)]
    pub vault_dir: String,
    #[serde(default = "default_obsidian_folder")]
    pub folder: String,
}

impl Default for ObsidianConfig {
    fn default() -> Self {
        Self {
            vault_dir: String::new(),
            folder: default_obsidian_folder(),
        }
    }
}

fn default_obsidian_folder() -> String {
    "Papers".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LlmConfig {
    #[serde(default)]
    pub profiles: Vec<LlmProfile>,
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub task_assignments: TaskAssignments,
    #[serde(default = "default_output_language")]
    pub output_language: String,
    #[serde(default)]
    pub export_dir: Option<String>,
    #[serde(default)]
    pub pdf_markdown: PdfMarkdownConfig,
    #[serde(default)]
    pub obsidian: ObsidianConfig,
}

fn default_output_language() -> String {
    "Chinese".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskAssignments {
    #[serde(default)]
    pub tldr: Option<TaskBinding>,
    #[serde(default)]
    pub quick_read: Option<TaskBinding>,
    #[serde(default)]
    pub translate: Option<TaskBinding>,
    #[serde(default)]
    pub tag: Option<TaskBinding>,
    #[serde(default)]
    pub link: Option<TaskBinding>,
    #[serde(default)]
    pub topic_survey: Option<TaskBinding>,
    #[serde(default)]
    pub ask: Option<TaskBinding>,
    #[serde(default)]
    pub lit_review: Option<TaskBinding>,
}

#[derive(Debug, Clone, Copy)]
pub enum TaskKind {
    Tldr,
    QuickRead,
    Translate,
    Tag,
    TopicSurvey,
    Ask,
}

impl TaskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tldr => "tldr",
            Self::QuickRead => "quick_read",
            Self::Translate => "translate",
            Self::Tag => "tag",
            Self::TopicSurvey => "topic_survey",
            Self::Ask => "ask",
        }
    }
}

#[cfg(test)]
impl LlmConfig {
    pub fn upsert(&mut self, p: LlmProfile) {
        if let Some(slot) = self.profiles.iter_mut().find(|x| x.name == p.name) {
            *slot = p;
        } else {
            self.profiles.push(p);
        }
    }
}

/// Resolve the single active reading model for all core Reader AI actions.
/// Core Reader actions MUST resolve through this one entry point instead of
/// per-feature planning chains; legacy per-task bindings stay in the config
/// file for compatibility but no longer steer core reading actions.
pub fn active_reading_profile(cfg: &LlmConfig) -> Result<LlmProfile> {
    active_profile(cfg).cloned()
}

pub fn active_profile(cfg: &LlmConfig) -> Result<&LlmProfile> {
    if cfg.profiles.is_empty() {
        return Err(anyhow!("no LLM profile configured; add one in Settings"));
    }
    if let Some(name) = cfg.active.as_deref().filter(|s| !s.is_empty()) {
        if let Some(p) = cfg.profiles.iter().find(|p| p.name == name) {
            return Ok(p);
        }
        tracing::warn!(
            active = name,
            fallback = cfg.profiles[0].name,
            "active LLM profile is missing; using first configured profile"
        );
    }
    Ok(&cfg.profiles[0])
}

/// Resolve the profile (and effective chat_model) for a given task. Returns an OWNED LlmProfile
/// because the model field may have been overridden by the task binding — callers downstream
/// just use `profile.chat_model` as before and don't need to know about the override.
pub fn active_profile_for_task(cfg: &LlmConfig, task: TaskKind) -> Result<LlmProfile> {
    let binding: Option<&TaskBinding> = match task {
        TaskKind::Tldr => cfg.task_assignments.tldr.as_ref(),
        TaskKind::QuickRead => cfg.task_assignments.quick_read.as_ref(),
        TaskKind::Translate => cfg.task_assignments.translate.as_ref(),
        TaskKind::Tag => cfg.task_assignments.tag.as_ref(),
        TaskKind::TopicSurvey => cfg.task_assignments.topic_survey.as_ref(),
        TaskKind::Ask => cfg.task_assignments.ask.as_ref(),
    };
    if let Some(b) = binding {
        let mut p = match cfg.profiles.iter().find(|x| x.name == b.profile) {
            Some(profile) => profile.clone(),
            None => {
                tracing::warn!(
                    bound = b.profile,
                    fallback = cfg.profiles.first().map(|p| p.name.as_str()).unwrap_or(""),
                    "task binding profile is missing; using default profile"
                );
                active_profile(cfg)?.clone()
            }
        };
        if let Some(m) = b.model.as_deref().filter(|s| !s.is_empty()) {
            p.chat_model = m.to_string();
        }
        return Ok(p);
    }
    Ok(active_profile(cfg)?.clone())
}
