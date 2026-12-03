//! Agent Client Protocol (ACP) stdio client for local CLI agents and adapters
//! (such as Codex ACP, Claude Agent ACP, Antigravity `agy acp`, Gemini CLI,
//! OpenCode, and Pi ACP).
//!
//! Each call runs in an isolated temporary directory with permission prompts
//! rejected by default so bounded host tasks cannot trigger arbitrary file writes
//! or shell execution.

use anyhow::{anyhow, Result};
use serde::Serialize;

use super::client::{ChatMessage, ChatResponse};
use super::profile::LlmProfile;

#[cfg(not(target_os = "android"))]
use super::client::strip_think_tags;
#[cfg(not(target_os = "android"))]
use super::profile::{ReasoningEffort, ThinkingMode};
#[cfg(not(target_os = "android"))]
use anyhow::Context;
#[cfg(not(target_os = "android"))]
use serde_json::{json, Value};
#[cfg(not(target_os = "android"))]
use std::ffi::OsString;
#[cfg(not(target_os = "android"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "android"))]
use std::process::Stdio;
#[cfg(not(target_os = "android"))]
use std::sync::{Arc, Mutex};
#[cfg(not(target_os = "android"))]
use std::time::Duration;
#[cfg(not(target_os = "android"))]
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
#[cfg(not(target_os = "android"))]
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

#[cfg(not(target_os = "android"))]
const ACP_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(not(target_os = "android"))]
const ACP_RUNNER_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(90);
#[cfg(not(target_os = "android"))]
const ACP_AUTH_TIMEOUT: Duration = Duration::from_secs(180);
#[cfg(not(target_os = "android"))]
const ACP_PROMPT_TIMEOUT: Duration = Duration::from_secs(180);
#[cfg(not(target_os = "android"))]
const ACP_STDERR_LIMIT: usize = 4096;
#[cfg(not(target_os = "android"))]
const NO_TOOLS_SYSTEM_RULE: &str =
    "Do not call tools or commands; answer directly using only the provided context.";

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum AcpPromptBlock {
    Text {
        text: String,
    },
    Image {
        #[serde(rename = "mimeType")]
        mime_type: String,
        data: String,
    },
}

#[derive(Debug, Clone, Default)]
pub(crate) struct AcpUsage {
    pub(crate) prompt_tokens: u32,
    pub(crate) completion_tokens: u32,
    pub(crate) cached_tokens: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct AcpCompletion {
    pub(crate) content: String,
    pub(crate) finish_reason: Option<String>,
    pub(crate) usage: AcpUsage,
    pub(crate) model: String,
}

#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AcpAgentKind {
    Antigravity,
    Codex,
    Claude,
    Gemini,
    OpenCode,
    Pi,
    Generic,
}

#[cfg(not(target_os = "android"))]
impl AcpAgentKind {
    pub(crate) fn from_profile(profile: &LlmProfile) -> Self {
        let cmd = profile
            .acp_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("agy");
        Self::detect(cmd, &profile.acp_args)
    }

    fn detect(raw_cmd: &str, args: &[String]) -> Self {
        let stem = Path::new(raw_cmd)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(raw_cmd)
            .to_ascii_lowercase();
        let joined_args = args.join(" ").to_ascii_lowercase();

        if stem == "agy" {
            Self::Antigravity
        } else if stem.contains("codex") || joined_args.contains("codex-acp") {
            Self::Codex
        } else if stem.contains("claude")
            || joined_args.contains("claude-agent-acp")
            || joined_args.contains("claude-code-acp")
        {
            Self::Claude
        } else if stem == "gemini" || joined_args.contains("gemini-cli") {
            Self::Gemini
        } else if stem.contains("opencode") || joined_args.contains("opencode") {
            Self::OpenCode
        } else if stem == "pi-acp" || joined_args.contains("pi-acp") {
            Self::Pi
        } else {
            Self::Generic
        }
    }

    pub(crate) fn default_model_label(self) -> &'static str {
        match self {
            Self::Antigravity => "agy-acp",
            Self::Codex => "codex-acp",
            Self::Claude => "claude-agent-acp",
            Self::Gemini => "gemini-acp",
            Self::OpenCode => "opencode-acp",
            Self::Pi => "pi-acp",
            Self::Generic => "acp",
        }
    }

    fn auth_hint(self) -> &'static str {
        match self {
            Self::Antigravity => "请先在终端运行 `agy acp --login` 登录账号",
            Self::Codex => "请点击本卡片的「登录 ACP」完成 ChatGPT 浏览器授权，或在终端运行 `codex login` / 配置 `OPENAI_API_KEY`",
            Self::Claude => "请先在终端运行 `claude` 完成登录，或配置 `CLAUDE_CODE_OAUTH_TOKEN` / `ANTHROPIC_API_KEY`",
            Self::Gemini => "请先在终端运行 `gemini` 完成 Google 登录，或配置 `GEMINI_API_KEY`",
            Self::OpenCode => "请先在终端运行 `opencode` 配置模型供应商凭证",
            Self::Pi => "请先在终端运行 `pi` 配置模型凭证",
            Self::Generic => "请先完成对应 ACP CLI 的本地登录或配置环境变量凭证",
        }
    }
}

#[cfg(not(target_os = "android"))]
pub(crate) fn default_model_label(profile: &LlmProfile) -> &'static str {
    AcpAgentKind::from_profile(profile).default_model_label()
}

#[cfg(target_os = "android")]
pub(crate) async fn list_models(_profile: &LlmProfile) -> Result<Vec<String>> {
    Err(anyhow!("ACP 本地 CLI 模式仅支持桌面端"))
}

#[cfg(target_os = "android")]
pub(crate) async fn authenticate(_profile: &LlmProfile) -> Result<String> {
    Err(anyhow!("ACP 本地 CLI 模式仅支持桌面端"))
}

#[cfg(target_os = "android")]
pub(crate) async fn stream_prompt<F>(
    _profile: &LlmProfile,
    _system_prompt: Option<String>,
    _prompt_blocks: Vec<AcpPromptBlock>,
    _on_chunk: F,
) -> Result<AcpCompletion>
where
    F: FnMut(&str) -> Result<()>,
{
    Err(anyhow!("ACP 本地 CLI 模式仅支持桌面端"))
}

#[cfg(target_os = "android")]
pub(crate) async fn chat_complete(
    _profile: &LlmProfile,
    _task_kind: &str,
    _messages: &[ChatMessage],
) -> Result<ChatResponse> {
    Err(anyhow!("ACP 本地 CLI 模式仅支持桌面端"))
}

#[cfg(not(target_os = "android"))]
fn handshake_timeout(profile: &LlmProfile) -> Duration {
    let raw_cmd = profile
        .acp_command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("agy");
    let stem = Path::new(raw_cmd)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(raw_cmd)
        .to_ascii_lowercase();
    if matches!(stem.as_str(), "npx" | "bunx" | "pnpx" | "uvx") {
        ACP_RUNNER_HANDSHAKE_TIMEOUT
    } else {
        ACP_HANDSHAKE_TIMEOUT
    }
}

#[cfg(not(target_os = "android"))]
pub(crate) async fn list_models(profile: &LlmProfile) -> Result<Vec<String>> {
    let timeout = handshake_timeout(profile);
    let session = tokio::time::timeout(timeout, AcpSession::connect(profile, None))
        .await
        .map_err(|_| anyhow!("ACP 模型列表获取超时（{}s）", timeout.as_secs()))??;
    Ok(session.available_models.clone())
}

/// Triggers ACP protocol-level authentication (for agents advertising `authMethods`,
/// such as `codex-acp`'s browser-based `chatgpt` OAuth flow) or returns an
/// actionable sign-in guide when the agent manages credentials externally.
#[cfg(not(target_os = "android"))]
pub(crate) async fn authenticate(profile: &LlmProfile) -> Result<String> {
    let timeout = handshake_timeout(profile);
    let agent_kind = AcpAgentKind::from_profile(profile);
    let mut session = tokio::time::timeout(timeout, AcpSession::initialize_only(profile))
        .await
        .map_err(|_| anyhow!("ACP 初始化连接超时（{}s）", timeout.as_secs()))??;

    let Some(method) = select_interactive_auth_method(&session.auth_methods) else {
        return Err(anyhow!(
            "当前 ACP 服务暂不支持应用内自动授权（{}）",
            agent_kind.auth_hint()
        ));
    };

    tokio::time::timeout(ACP_AUTH_TIMEOUT, session.authenticate(&method.id))
        .await
        .map_err(|_| anyhow!("ACP 授权登录超时（{}s）", ACP_AUTH_TIMEOUT.as_secs()))??;

    let label = if method.name.is_empty() {
        method.id.as_str()
    } else {
        method.name.as_str()
    };
    Ok(format!("已完成 ACP 登录授权（{label}）"))
}

#[cfg(not(target_os = "android"))]
pub(crate) async fn chat_complete(
    profile: &LlmProfile,
    task_kind: &str,
    messages: &[ChatMessage],
) -> Result<ChatResponse> {
    let (system_prompt, prompt_text) = format_chat_messages(messages);
    let completion = stream_prompt(
        profile,
        Some(system_prompt),
        vec![AcpPromptBlock::Text { text: prompt_text }],
        |_| Ok(()),
    )
    .await?;

    let content = strip_think_tags(&completion.content);
    if content.is_empty()
        && !completion.finish_reason.as_deref().is_some_and(|r| {
            r.eq_ignore_ascii_case("length") || r.eq_ignore_ascii_case("max_tokens")
        })
    {
        return Err(anyhow!(
            "ACP model `{}` returned no final answer (finish_reason={:?}, prompt_tokens={}, completion_tokens={})",
            completion.model,
            completion.finish_reason,
            completion.usage.prompt_tokens,
            completion.usage.completion_tokens,
        ));
    }

    tracing::info!(
        task_kind,
        model = %completion.model,
        prompt_tokens = completion.usage.prompt_tokens,
        completion_tokens = completion.usage.completion_tokens,
        finish_reason = ?completion.finish_reason,
        response_chars = content.chars().count(),
        "ACP chat request completed"
    );

    Ok(ChatResponse {
        content,
        finish_reason: completion.finish_reason,
        prompt_tokens: completion.usage.prompt_tokens,
        completion_tokens: completion.usage.completion_tokens,
        model: completion.model,
    })
}

#[cfg(not(target_os = "android"))]
pub(crate) async fn stream_prompt<F>(
    profile: &LlmProfile,
    system_prompt: Option<String>,
    mut prompt_blocks: Vec<AcpPromptBlock>,
    mut on_chunk: F,
) -> Result<AcpCompletion>
where
    F: FnMut(&str) -> Result<()>,
{
    let timeout = handshake_timeout(profile);
    let effective_system = combine_system_prompt(system_prompt.as_deref());
    let mut session = tokio::time::timeout(
        timeout,
        AcpSession::connect(profile, Some(effective_system.as_str())),
    )
    .await
    .map_err(|_| anyhow!("ACP 初始化连接超时（{}s）", timeout.as_secs()))??;

    if !session.supports_sys_append {
        prepend_system_instructions(&mut prompt_blocks, &effective_system);
    }

    let requested_model = profile.chat_model.trim();
    if !requested_model.is_empty()
        && requested_model != "default"
        && session.current_model_id.as_deref() != Some(requested_model)
    {
        tokio::time::timeout(timeout, session.set_model(requested_model))
            .await
            .map_err(|_| anyhow!("ACP 设置模型 `{requested_model}` 超时"))??;
    }

    if let Some((config_id, value)) =
        resolve_thought_option(profile, session.thought_config.as_ref())
    {
        let _ = tokio::time::timeout(timeout, session.set_config_option(&config_id, &value)).await;
    }

    let req_id = session.next_id();
    let prompt_req = json!({
        "jsonrpc": "2.0",
        "id": req_id,
        "method": "session/prompt",
        "params": {
            "sessionId": session.session_id,
            "prompt": prompt_blocks,
        }
    });
    session.send_json(&prompt_req).await?;

    let mut accumulated = String::new();
    let prompt_fut = session.read_until_response(req_id, |notification| {
        if notification.get("method").and_then(Value::as_str) != Some("session/update") {
            return Ok(());
        }
        let Some(update) = notification.get("params").and_then(|p| p.get("update")) else {
            return Ok(());
        };
        if update.get("sessionUpdate").and_then(Value::as_str) != Some("agent_message_chunk") {
            return Ok(());
        }
        if let Some(content) = update.get("content") {
            emit_content_text(content, &mut on_chunk, &mut accumulated)?;
        }
        Ok(())
    });

    let result = match tokio::time::timeout(ACP_PROMPT_TIMEOUT, prompt_fut).await {
        Ok(res) => res?,
        Err(_) => {
            let cancel_note = json!({
                "jsonrpc": "2.0",
                "method": "session/cancel",
                "params": { "sessionId": session.session_id }
            });
            let _ = session.send_json(&cancel_note).await;
            return Err(anyhow!("ACP 请求超时（{}s）", ACP_PROMPT_TIMEOUT.as_secs()));
        }
    };

    let finish_reason = result
        .get("stopReason")
        .and_then(Value::as_str)
        .map(map_stop_reason);
    let usage = parse_usage(
        result
            .get("usage")
            .or_else(|| result.pointer("/_meta/usage")),
    );
    let model = if !requested_model.is_empty() && requested_model != "default" {
        requested_model.to_string()
    } else {
        session
            .current_model_id
            .clone()
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| default_model_label(profile).to_string())
    };

    Ok(AcpCompletion {
        content: accumulated,
        finish_reason,
        usage,
        model,
    })
}

#[cfg(not(target_os = "android"))]
fn emit_content_text<F>(content: &Value, on_chunk: &mut F, accumulated: &mut String) -> Result<()>
where
    F: FnMut(&str) -> Result<()>,
{
    match content {
        Value::Object(_) if content.get("type").and_then(Value::as_str) == Some("text") => {
            if let Some(text) = content.get("text").and_then(Value::as_str) {
                if !text.is_empty() {
                    on_chunk(text)?;
                    accumulated.push_str(text);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                emit_content_text(item, on_chunk, accumulated)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub(crate) fn format_chat_messages(messages: &[ChatMessage]) -> (String, String) {
    let mut system_parts = Vec::new();
    let mut convo_msgs = Vec::new();

    for msg in messages {
        let trimmed = msg.content.trim();
        if trimmed.is_empty() {
            continue;
        }
        if msg.role.eq_ignore_ascii_case("system") {
            system_parts.push(trimmed.to_string());
        } else {
            convo_msgs.push(msg);
        }
    }

    let system_prompt = system_parts.join("\n\n");
    let prompt_text = match convo_msgs.as_slice() {
        [] => String::new(),
        [only] if only.role.eq_ignore_ascii_case("user") => only.content.clone(),
        many => many
            .iter()
            .map(|msg| {
                let label = if msg.role.eq_ignore_ascii_case("assistant") {
                    "Assistant"
                } else {
                    "User"
                };
                format!("{label}:\n{}", msg.content)
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
    };

    (system_prompt, prompt_text)
}

#[cfg(not(target_os = "android"))]
fn combine_system_prompt(user_system: Option<&str>) -> String {
    match user_system.map(str::trim).filter(|s| !s.is_empty()) {
        Some(sys) => format!("{sys}\n\n{NO_TOOLS_SYSTEM_RULE}"),
        None => NO_TOOLS_SYSTEM_RULE.to_string(),
    }
}

#[cfg(not(target_os = "android"))]
fn prepend_system_instructions(blocks: &mut Vec<AcpPromptBlock>, system: &str) {
    let prefix = format!("[System Instructions]\n{system}\n\n");
    if let Some(AcpPromptBlock::Text { text }) = blocks
        .iter_mut()
        .find(|b| matches!(b, AcpPromptBlock::Text { .. }))
    {
        *text = format!("{prefix}{text}");
    } else {
        blocks.insert(0, AcpPromptBlock::Text { text: prefix });
    }
}

#[cfg(not(target_os = "android"))]
fn mapped_thought_level(profile: &LlmProfile) -> Option<&'static str> {
    match profile.reasoning_effort {
        ReasoningEffort::Low => Some("low"),
        ReasoningEffort::Medium => Some("medium"),
        ReasoningEffort::High => Some("high"),
        ReasoningEffort::Auto => match profile.thinking_mode {
            ThinkingMode::Disabled => Some("low"),
            ThinkingMode::Auto | ThinkingMode::Enabled => None,
        },
    }
}

#[cfg(not(target_os = "android"))]
fn resolve_thought_option(
    profile: &LlmProfile,
    thought_config: Option<&ThoughtConfig>,
) -> Option<(String, String)> {
    let desired = mapped_thought_level(profile)?;
    let Some(cfg) = thought_config else {
        return Some(("thought_level".to_string(), desired.to_string()));
    };
    if cfg.values.is_empty() {
        return Some((cfg.id.clone(), desired.to_string()));
    }
    let candidates: &[&str] = if profile.reasoning_effort == ReasoningEffort::Auto
        && profile.thinking_mode == ThinkingMode::Disabled
    {
        &["off", "none", "disabled", "minimal", "low"]
    } else {
        match desired {
            "low" => &["low", "minimal"],
            "medium" => &["medium", "med", "balanced"],
            "high" => &["high", "xhigh", "max"],
            other => &[other][..],
        }
    };
    for candidate in candidates {
        if let Some(matched) = cfg
            .values
            .iter()
            .find(|v| v.eq_ignore_ascii_case(candidate))
        {
            return Some((cfg.id.clone(), matched.clone()));
        }
    }
    None
}

#[cfg(not(target_os = "android"))]
fn map_stop_reason(reason: &str) -> String {
    match reason {
        "max_tokens" => "length".to_string(),
        "end_turn" => "stop".to_string(),
        other => other.to_string(),
    }
}

#[cfg(not(target_os = "android"))]
fn parse_usage(raw: Option<&Value>) -> AcpUsage {
    let Some(u) = raw else {
        return AcpUsage::default();
    };
    let get_u32 = |key: &str| -> u32 {
        u.get(key)
            .and_then(Value::as_u64)
            .map(|v| v.min(u32::MAX as u64) as u32)
            .unwrap_or(0)
    };
    AcpUsage {
        prompt_tokens: get_u32("inputTokens"),
        completion_tokens: get_u32("outputTokens"),
        cached_tokens: get_u32("cachedReadTokens"),
    }
}

#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone)]
struct AcpAuthMethod {
    id: String,
    name: String,
}

#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone)]
struct ThoughtConfig {
    id: String,
    values: Vec<String>,
}

#[cfg(not(target_os = "android"))]
#[derive(Debug, Default)]
struct SessionConfigInfo {
    available_models: Vec<String>,
    current_model_id: Option<String>,
    model_config_id: Option<String>,
    thought_config: Option<ThoughtConfig>,
}

#[cfg(not(target_os = "android"))]
fn select_interactive_auth_method(methods: &[AcpAuthMethod]) -> Option<AcpAuthMethod> {
    let is_env_key_method = |m: &AcpAuthMethod| {
        let id = m.id.to_ascii_lowercase();
        let name = m.name.to_ascii_lowercase();
        id.contains("api-key")
            || id.contains("api_key")
            || id.contains("apikey")
            || name.contains("api key")
            || name.contains("api_key")
    };
    let is_browser_oauth = |m: &AcpAuthMethod| {
        let id = m.id.to_ascii_lowercase();
        let name = m.name.to_ascii_lowercase();
        id == "chatgpt"
            || id == "chat-gpt"
            || id.contains("oauth")
            || name.contains("chatgpt")
            || name.contains("oauth")
            || name.contains("login")
    };

    methods
        .iter()
        .find(|m| is_browser_oauth(m))
        .or_else(|| methods.iter().find(|m| !is_env_key_method(m)))
        .cloned()
}

#[cfg(not(target_os = "android"))]
struct AcpSession {
    process: AcpProcess,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    agent_kind: AcpAgentKind,
    next_request_id: u64,
    session_id: String,
    current_model_id: Option<String>,
    available_models: Vec<String>,
    model_config_id: Option<String>,
    thought_config: Option<ThoughtConfig>,
    auth_methods: Vec<AcpAuthMethod>,
    supports_sys_append: bool,
}

#[cfg(not(target_os = "android"))]
impl AcpSession {
    fn next_id(&mut self) -> u64 {
        let id = self.next_request_id;
        self.next_request_id += 1;
        id
    }

    async fn initialize_only(profile: &LlmProfile) -> Result<Self> {
        let agent_kind = AcpAgentKind::from_profile(profile);
        let mut process = AcpProcess::spawn(profile, agent_kind)?;
        let stdin = process
            .stdin
            .take()
            .context("ACP process stdin handle missing")?;
        let stdout = process
            .stdout
            .take()
            .context("ACP process stdout handle missing")?;

        let mut session = Self {
            process,
            stdin,
            stdout: BufReader::new(stdout),
            agent_kind,
            next_request_id: 1,
            session_id: String::new(),
            current_model_id: None,
            available_models: Vec::new(),
            model_config_id: None,
            thought_config: None,
            auth_methods: Vec::new(),
            supports_sys_append: false,
        };

        let init_id = session.next_id();
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": init_id,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {}
            }
        });
        session.send_json(&init_req).await?;
        let init_res = session.read_until_response(init_id, |_| Ok(())).await?;
        session.supports_sys_append = init_res
            .pointer("/agentCapabilities/_meta/antigravity/systemPrompt/append")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        session.auth_methods = extract_auth_methods(&init_res);
        Ok(session)
    }

    async fn connect(profile: &LlmProfile, system_prompt: Option<&str>) -> Result<Self> {
        let mut session = Self::initialize_only(profile).await?;

        let mut new_params = json!({
            "cwd": session.process.scratch_dir.to_string_lossy().to_string(),
            "mcpServers": []
        });
        if session.supports_sys_append {
            if let Some(sys) = system_prompt.map(str::trim).filter(|s| !s.is_empty()) {
                new_params["_meta"] = json!({
                    "antigravity": {
                        "systemPrompt": {
                            "append": sys
                        }
                    }
                });
            }
        }
        let new_id = session.next_id();
        let new_req = json!({
            "jsonrpc": "2.0",
            "id": new_id,
            "method": "session/new",
            "params": new_params
        });
        session.send_json(&new_req).await?;
        let new_res = session.read_until_response(new_id, |_| Ok(())).await?;

        session.session_id = new_res
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .context("ACP session/new returned missing sessionId")?
            .to_string();

        let cfg = extract_session_config(&new_res);
        session.current_model_id = cfg.current_model_id;
        session.available_models = cfg.available_models;
        session.model_config_id = cfg.model_config_id;
        session.thought_config = cfg.thought_config;

        Ok(session)
    }

    async fn authenticate(&mut self, method_id: &str) -> Result<()> {
        let auth_id = self.next_id();
        let req = json!({
            "jsonrpc": "2.0",
            "id": auth_id,
            "method": "authenticate",
            "params": {
                "methodId": method_id
            }
        });
        self.send_json(&req).await?;
        self.read_until_response(auth_id, |_| Ok(()))
            .await
            .map(|_| ())
    }

    async fn set_model(&mut self, model_id: &str) -> Result<()> {
        let req_id = self.next_id();
        let req = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "session/set_model",
            "params": {
                "sessionId": self.session_id,
                "modelId": model_id
            }
        });
        self.send_json(&req).await?;
        match self.read_until_response(req_id, |_| Ok(())).await {
            Ok(_) => Ok(()),
            Err(primary_err) => {
                let config_id = self
                    .model_config_id
                    .clone()
                    .unwrap_or_else(|| "model".to_string());
                self.set_config_option(&config_id, model_id)
                    .await
                    .map_err(|fallback_err| {
                        anyhow!(
                            "ACP 模型 `{model_id}` 选择失败: {primary_err} (config fallback: {fallback_err})"
                        )
                    })
            }
        }
    }

    async fn set_config_option(&mut self, config_id: &str, value: &str) -> Result<()> {
        let req_id = self.next_id();
        let req = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "session/set_config_option",
            "params": {
                "sessionId": self.session_id,
                "configId": config_id,
                "value": value
            }
        });
        self.send_json(&req).await?;
        self.read_until_response(req_id, |_| Ok(()))
            .await
            .map(|_| ())
    }

    async fn send_json(&mut self, value: &Value) -> Result<()> {
        let mut line = serde_json::to_string(value)?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .context("write ACP request to stdin")?;
        self.stdin.flush().await.context("flush ACP stdin")?;
        Ok(())
    }

    async fn read_until_response<F>(
        &mut self,
        expected_id: u64,
        mut on_notification: F,
    ) -> Result<Value>
    where
        F: FnMut(&Value) -> Result<()>,
    {
        let mut buf = String::new();
        loop {
            buf.clear();
            let n = self
                .stdout
                .read_line(&mut buf)
                .await
                .context("read ACP stdout")?;
            if n == 0 {
                let stderr = self.process.stderr_tail();
                return Err(anyhow!(
                    "ACP 进程在返回响应前意外退出{}",
                    if stderr.is_empty() {
                        String::new()
                    } else {
                        format!(": {stderr}")
                    }
                ));
            }
            let trimmed = buf.trim();
            if trimmed.is_empty() || !trimmed.starts_with('{') {
                continue;
            }
            let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };

            if let Some(method) = obj.get("method").and_then(Value::as_str) {
                if let Some(req_id) = obj.get("id") {
                    self.reply_server_request(req_id, method, obj.get("params"))
                        .await?;
                } else {
                    on_notification(&obj)?;
                }
                continue;
            }

            if obj.get("id").and_then(Value::as_u64) == Some(expected_id) {
                if let Some(err) = obj.get("error").filter(|v| !v.is_null()) {
                    return Err(anyhow!("{}", format_jsonrpc_error(err, self.agent_kind)));
                }
                return Ok(obj.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    async fn reply_server_request(
        &mut self,
        req_id: &Value,
        method: &str,
        params: Option<&Value>,
    ) -> Result<()> {
        let reply = if method == "session/request_permission" {
            let reject_id = params
                .and_then(|p| p.get("options"))
                .and_then(Value::as_array)
                .and_then(|opts| {
                    opts.iter()
                        .find(|opt| {
                            matches!(
                                opt.get("kind").and_then(Value::as_str),
                                Some("reject_once" | "reject_always")
                            )
                        })
                        .and_then(|opt| opt.get("optionId").and_then(Value::as_str))
                });
            let outcome = match reject_id {
                Some(option_id) => json!({
                    "outcome": "selected",
                    "optionId": option_id
                }),
                None => json!({ "outcome": "cancelled" }),
            };
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": { "outcome": outcome }
            })
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {
                    "code": -32601,
                    "message": "Unsupported client method"
                }
            })
        };
        self.send_json(&reply).await
    }
}

#[cfg(not(target_os = "android"))]
fn extract_auth_methods(init_res: &Value) -> Vec<AcpAuthMethod> {
    let mut methods = Vec::new();
    let Some(items) = init_res.get("authMethods").and_then(Value::as_array) else {
        return methods;
    };
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or(id)
            .to_string();
        methods.push(AcpAuthMethod {
            id: id.to_string(),
            name,
        });
    }
    methods
}

#[cfg(not(target_os = "android"))]
fn push_unique_string(out: &mut Vec<String>, candidate: &str) {
    let trimmed = candidate.trim();
    if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
        out.push(trimmed.to_string());
    }
}

#[cfg(not(target_os = "android"))]
fn extract_select_values(options: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for item in options {
        if let Some(val) = item.get("value").and_then(Value::as_str) {
            push_unique_string(&mut out, val);
        } else if let Some(group_options) = item.get("options").and_then(Value::as_array) {
            for val in extract_select_values(group_options) {
                push_unique_string(&mut out, &val);
            }
        }
    }
    out
}

#[cfg(not(target_os = "android"))]
fn extract_session_config(new_res: &Value) -> SessionConfigInfo {
    let mut info = SessionConfigInfo {
        current_model_id: new_res
            .pointer("/models/currentModelId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        ..Default::default()
    };

    if let Some(items) = new_res
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
    {
        for item in items {
            if let Some(id) = item.get("modelId").and_then(Value::as_str) {
                push_unique_string(&mut info.available_models, id);
            }
        }
    }

    if let Some(configs) = new_res.get("configOptions").and_then(Value::as_array) {
        for cfg in configs {
            let id = cfg
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let category = cfg
                .get("category")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let values = cfg
                .get("options")
                .and_then(Value::as_array)
                .map(|arr| extract_select_values(arr))
                .unwrap_or_default();

            if category == "model" || id == "model" {
                if !id.is_empty() && info.model_config_id.is_none() {
                    info.model_config_id = Some(id.to_string());
                }
                if info.current_model_id.is_none() {
                    info.current_model_id = cfg
                        .get("currentValue")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                }
                for val in values {
                    push_unique_string(&mut info.available_models, &val);
                }
            } else if info.thought_config.is_none()
                && !id.is_empty()
                && (category == "thought_level"
                    || matches!(
                        id,
                        "thought_level"
                            | "reasoning_effort"
                            | "model_reasoning_effort"
                            | "thinking"
                    ))
            {
                info.thought_config = Some(ThoughtConfig {
                    id: id.to_string(),
                    values,
                });
            }
        }
    }

    info
}

#[cfg(not(target_os = "android"))]
fn format_jsonrpc_error(err: &Value, agent_kind: AcpAgentKind) -> String {
    let code = err.get("code").and_then(Value::as_i64);
    let msg = err
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| err.to_string());
    let lower = msg.to_ascii_lowercase();
    let is_auth = code == Some(-32000)
        || lower.contains("login")
        || lower.contains("auth")
        || lower.contains("unauthenticated")
        || lower.contains("unauthorized")
        || lower.contains("credential")
        || lower.contains("api key")
        || lower.contains("api_key");
    if is_auth {
        format!("ACP 认证失败: {msg}（{}）", agent_kind.auth_hint())
    } else {
        format!("ACP 请求失败: {msg}")
    }
}

#[cfg(not(target_os = "android"))]
struct AcpProcess {
    child: Child,
    pid: Option<u32>,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    stderr_tail: Arc<Mutex<String>>,
    scratch_dir: PathBuf,
}

#[cfg(not(target_os = "android"))]
impl AcpProcess {
    fn spawn(profile: &LlmProfile, agent_kind: AcpAgentKind) -> Result<Self> {
        let (exe, args, augmented_path) = resolve_acp_command(profile, agent_kind)?;
        let scratch_dir = std::env::temp_dir().join(format!("litfolio-acp-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&scratch_dir)
            .with_context(|| format!("create ACP scratch directory {}", scratch_dir.display()))?;

        let mut std_cmd = build_std_command(&exe, &args, &scratch_dir, &augmented_path);

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            std_cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            std_cmd.creation_flags(0x08000000);
        }

        let mut cmd = Command::from(std_cmd);
        cmd.kill_on_drop(true);
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                let _ = std::fs::remove_dir_all(&scratch_dir);
                return Err(err).with_context(|| format!("启动 ACP 命令 `{}` 失败", exe.display()));
            }
        };

        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stderr_tail = Arc::new(Mutex::new(String::new()));

        if let Some(mut stderr) = stderr {
            let tail = Arc::clone(&stderr_tail);
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                loop {
                    match stderr.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let chunk = String::from_utf8_lossy(&buf[..n]);
                            if let Ok(mut guard) = tail.lock() {
                                guard.push_str(&chunk);
                                if guard.len() > ACP_STDERR_LIMIT {
                                    let mut cut = guard.len() - ACP_STDERR_LIMIT;
                                    while !guard.is_char_boundary(cut) && cut < guard.len() {
                                        cut += 1;
                                    }
                                    guard.drain(..cut);
                                }
                            }
                        }
                    }
                }
            });
        }

        Ok(Self {
            child,
            pid,
            stdin,
            stdout,
            stderr_tail,
            scratch_dir,
        })
    }

    fn stderr_tail(&self) -> String {
        self.stderr_tail
            .lock()
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }
}

#[cfg(not(target_os = "android"))]
fn build_std_command(
    exe: &Path,
    args: &[String],
    scratch_dir: &Path,
    augmented_path: &OsString,
) -> std::process::Command {
    #[cfg(windows)]
    if is_windows_batch_script(exe) {
        use std::os::windows::process::CommandExt;
        let comspec = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
        let mut cmd = std::process::Command::new(comspec);
        cmd.raw_arg(format!("/d /s /c \"{}\"", windows_cmd_line(exe, args)));
        cmd.current_dir(scratch_dir)
            .env("PATH", augmented_path)
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        return cmd;
    }

    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .current_dir(scratch_dir)
        .env("PATH", augmented_path)
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

#[cfg(all(not(target_os = "android"), any(windows, test)))]
fn is_windows_batch_script(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

#[cfg(all(not(target_os = "android"), any(windows, test)))]
fn quote_cmd_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg.bytes().any(|b| {
            matches!(
                b,
                b' ' | b'\t' | b'"' | b'&' | b'|' | b'<' | b'>' | b'^' | b'(' | b')' | b'%' | b'!'
            )
        })
    {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

#[cfg(all(not(target_os = "android"), any(windows, test)))]
fn windows_cmd_line(exe: &Path, args: &[String]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(quote_cmd_arg(&exe.to_string_lossy()));
    for arg in args {
        parts.push(quote_cmd_arg(arg));
    }
    parts.join(" ")
}

#[cfg(not(target_os = "android"))]
impl Drop for AcpProcess {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            #[cfg(unix)]
            if let Some(pid) = self.pid {
                unsafe {
                    libc::kill(-(pid as i32), libc::SIGKILL);
                }
            }
            #[cfg(windows)]
            if let Some(pid) = self.pid {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("taskkill")
                    .creation_flags(0x08000000)
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .status();
            }
            let _ = self.child.start_kill();
        }
        let _ = std::fs::remove_dir_all(&self.scratch_dir);
    }
}

#[cfg(not(target_os = "android"))]
fn resolve_acp_command(
    profile: &LlmProfile,
    agent_kind: AcpAgentKind,
) -> Result<(PathBuf, Vec<String>, OsString)> {
    let explicit_cmd = profile
        .acp_command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw_cmd = explicit_cmd.unwrap_or("agy");

    let mut args = if profile.acp_args.is_empty() {
        if explicit_cmd.is_none() || is_agy_command(raw_cmd, Path::new(raw_cmd)) {
            vec!["acp".to_string()]
        } else {
            Vec::new()
        }
    } else {
        profile.acp_args.clone()
    };

    let search_dirs = build_search_dirs();
    let exe = if raw_cmd.contains('/') || raw_cmd.contains('\\') {
        let candidate = PathBuf::from(raw_cmd);
        if !is_executable(&candidate) {
            return Err(anyhow!(
                "{}",
                format_missing_command_error(raw_cmd, agent_kind)
            ));
        }
        candidate
    } else {
        find_in_dirs(raw_cmd, &search_dirs)
            .ok_or_else(|| anyhow!("{}", format_missing_command_error(raw_cmd, agent_kind)))?
    };

    if is_agy_command(raw_cmd, &exe) {
        if !args.iter().any(|a| a == "--sandbox") {
            args.push("--sandbox".to_string());
        }
        if !args.iter().any(|a| {
            a == "--include-default-customizations"
                || a.starts_with("--include-default-customizations=")
        }) {
            args.push("--include-default-customizations=false".to_string());
        }
    }

    let augmented_path = std::env::join_paths(&search_dirs)
        .unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default());
    Ok((exe, args, augmented_path))
}

#[cfg(not(target_os = "android"))]
fn format_missing_command_error(raw_cmd: &str, agent_kind: AcpAgentKind) -> String {
    let stem = Path::new(raw_cmd)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(raw_cmd)
        .to_ascii_lowercase();
    if matches!(stem.as_str(), "npx" | "bunx" | "pnpx") {
        return format!(
            "找不到命令 `{raw_cmd}`（Node.js 运行时）。请先安装 Node.js LTS（macOS 可执行 `brew install node` 或从 nodejs.org 下载安装；Windows 可从 nodejs.org 安装后重启应用），或在设置中填写完整可执行文件路径。"
        );
    }
    match agent_kind {
        AcpAgentKind::Antigravity => format!(
            "找不到 ACP 命令 `{raw_cmd}`。请确认已安装 Antigravity CLI（agy）并执行 `agy acp --login` 登录，或在模型设置中填写完整可执行文件路径。"
        ),
        AcpAgentKind::Codex => format!(
            "找不到 Codex ACP 命令 `{raw_cmd}`。推荐使用 `npx -y @agentclientprotocol/codex-acp`（需安装 Node.js），或在终端全局安装 `@agentclientprotocol/codex-acp` 后填写完整路径。"
        ),
        AcpAgentKind::Claude => format!(
            "找不到 Claude ACP 命令 `{raw_cmd}`。推荐使用 `npx -y @agentclientprotocol/claude-agent-acp`（需安装 Node.js），或在终端全局安装 `@agentclientprotocol/claude-agent-acp` 后填写完整路径。"
        ),
        AcpAgentKind::Gemini => format!(
            "找不到 Gemini CLI 命令 `{raw_cmd}`。请确认已安装 `@google/gemini-cli` 并在终端完成登录，或在模型设置中填写完整可执行文件路径。"
        ),
        AcpAgentKind::OpenCode => format!(
            "找不到 OpenCode 命令 `{raw_cmd}`。请确认已安装 OpenCode CLI，或在模型设置中填写完整可执行文件路径。"
        ),
        AcpAgentKind::Pi => format!(
            "找不到 Pi ACP 命令 `{raw_cmd}`。请确认已安装 `pi-acp`，或在模型设置中填写完整可执行文件路径。"
        ),
        AcpAgentKind::Generic => format!(
            "找不到 ACP 命令 `{raw_cmd}`。请确认已安装对应的 ACP CLI / 适配器（如 codex-acp、claude-agent-acp、agy、gemini、opencode），或在模型设置中填写完整可执行文件路径。"
        ),
    }
}

#[cfg(not(target_os = "android"))]
fn is_agy_command(raw_cmd: &str, exe: &Path) -> bool {
    let check = |p: &Path| {
        p.file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|stem| stem.eq_ignore_ascii_case("agy"))
    };
    check(exe) || check(Path::new(raw_cmd))
}

#[cfg(not(target_os = "android"))]
fn push_unique_dir(dirs: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !candidate.as_os_str().is_empty() && !dirs.contains(&candidate) {
        dirs.push(candidate);
    }
}

#[cfg(not(target_os = "android"))]
fn build_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        for entry in std::env::split_paths(&path) {
            push_unique_dir(&mut dirs, entry);
        }
    }

    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".gemini/antigravity-cli/bin",
            "bin",
            ".local/bin",
            ".npm-global/bin",
            ".npm/bin",
            ".volta/bin",
            ".bun/bin",
            ".cargo/bin",
            ".local/share/pnpm",
            ".local/share/mise/shims",
            ".asdf/shims",
            ".nvm/current/bin",
            ".local/share/fnm/aliases/default/bin",
        ] {
            push_unique_dir(&mut dirs, home.join(rel));
        }

        #[cfg(target_os = "macos")]
        push_unique_dir(
            &mut dirs,
            home.join("Library/Application Support/fnm/aliases/default/bin"),
        );

        #[cfg(unix)]
        {
            let nvm_nodes = home.join(".nvm/versions/node");
            if let Ok(entries) = std::fs::read_dir(&nvm_nodes) {
                let mut versions: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|entry| entry.path().join("bin")))
                    .filter(|p| p.is_dir())
                    .collect();
                versions.sort();
                versions.reverse();
                for bin_dir in versions {
                    push_unique_dir(&mut dirs, bin_dir);
                }
            }
        }
    }

    #[cfg(unix)]
    for sys in ["/opt/homebrew/bin", "/usr/local/bin"] {
        push_unique_dir(&mut dirs, PathBuf::from(sys));
    }

    #[cfg(target_os = "macos")]
    for app_dir in [
        "/Applications/Codex.app/Contents/Resources",
        "/Applications/ChatGPT.app/Contents/Resources",
    ] {
        push_unique_dir(&mut dirs, PathBuf::from(app_dir));
    }

    #[cfg(windows)]
    {
        for env_key in [
            "APPDATA",
            "LOCALAPPDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "VOLTA_HOME",
            "NVM_SYMLINK",
            "NVM_HOME",
        ] {
            if let Some(val) = std::env::var_os(env_key) {
                let base = PathBuf::from(val);
                match env_key {
                    "APPDATA" => push_unique_dir(&mut dirs, base.join("npm")),
                    "LOCALAPPDATA" => {
                        push_unique_dir(&mut dirs, base.join("pnpm"));
                        push_unique_dir(&mut dirs, base.join("Programs").join("nodejs"));
                        push_unique_dir(
                            &mut dirs,
                            base.join("Programs")
                                .join("OpenAI")
                                .join("Codex")
                                .join("bin"),
                        );
                    }
                    "ProgramFiles" | "ProgramFiles(x86)" => {
                        push_unique_dir(&mut dirs, base.join("nodejs"));
                    }
                    "VOLTA_HOME" => push_unique_dir(&mut dirs, base.join("bin")),
                    _ => push_unique_dir(&mut dirs, base),
                }
            }
        }
    }

    dirs
}

#[cfg(not(target_os = "android"))]
fn find_in_dirs(cmd: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut names = vec![cmd.to_string()];
    #[cfg(windows)]
    if Path::new(cmd).extension().is_none() {
        names.push(format!("{cmd}.exe"));
        names.push(format!("{cmd}.cmd"));
        names.push(format!("{cmd}.bat"));
    }
    for dir in dirs {
        for name in &names {
            let candidate = dir.join(name);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(not(target_os = "android"))]
fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::ai::profile::{LlmProvider, ThinkingFormat};

    fn mock_acp_profile(script: &str, model: &str) -> LlmProfile {
        LlmProfile {
            name: "mock-acp".into(),
            provider: LlmProvider::Acp,
            base_url: String::new(),
            api_key: String::new(),
            acp_command: Some("python3".into()),
            acp_args: vec!["-u".into(), "-c".into(), script.into()],
            chat_model: model.into(),
            embed_model: None,
            max_tokens: 1024,
            temperature: 0.3,
            thinking_mode: ThinkingMode::Auto,
            thinking_format: ThinkingFormat::Omit,
            reasoning_effort: ReasoningEffort::Low,
        }
    }

    #[tokio::test]
    async fn list_models_parses_available_models() {
        let script = r#"
import sys, json
for line in sys.stdin:
    msg = json.loads(line)
    mid = msg["id"]
    if msg["method"] == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1,"agentCapabilities":{"_meta":{"antigravity":{"systemPrompt":{"append":True}}}}}}), flush=True)
    elif msg["method"] == "session/new":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"sessionId":"s-1","models":{"currentModelId":"gemini-4-neon-high","availableModels":[{"modelId":"gemini-4-neon-high"},{"modelId":"gemini-4-hydrogen-low"}]}}}), flush=True)
        break
"#;
        let models = list_models(&mock_acp_profile(script, "default"))
            .await
            .unwrap();
        assert_eq!(models, vec!["gemini-4-neon-high", "gemini-4-hydrogen-low"]);
    }

    #[tokio::test]
    async fn list_models_parses_grouped_config_options() {
        let script = r#"
import sys, json
for line in sys.stdin:
    msg = json.loads(line)
    mid = msg["id"]
    if msg["method"] == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1}}), flush=True)
    elif msg["method"] == "session/new":
        print(json.dumps({
            "jsonrpc":"2.0",
            "id":mid,
            "result":{
                "sessionId":"s-cfg",
                "configOptions":[
                    {
                        "id":"selected_model",
                        "category":"model",
                        "currentValue":"gpt-5-codex",
                        "options":[
                            {"group":"OpenAI","options":[{"value":"gpt-5-codex","name":"GPT-5 Codex"},{"value":"o3","name":"o3"}]}
                        ]
                    },
                    {
                        "id":"reasoning_effort",
                        "category":"thought_level",
                        "currentValue":"medium",
                        "options":[{"value":"low"},{"value":"medium"},{"value":"high"}]
                    }
                ]
            }
        }), flush=True)
        break
"#;
        let models = list_models(&mock_acp_profile(script, "default"))
            .await
            .unwrap();
        assert_eq!(models, vec!["gpt-5-codex", "o3"]);
    }

    #[tokio::test]
    async fn chat_complete_streams_chunks_strips_think_and_rejects_permissions() {
        let script = r#"
import sys, json
seen = {}
for line in sys.stdin:
    msg = json.loads(line)
    mid = msg.get("id")
    method = msg.get("method")
    if method == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1,"agentCapabilities":{"_meta":{"antigravity":{"systemPrompt":{"append":True}}}}}}), flush=True)
    elif method == "session/new":
        seen["sys"] = msg["params"]["_meta"]["antigravity"]["systemPrompt"]["append"]
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"sessionId":"s-2","models":{"currentModelId":"gemini-4-neon-high","availableModels":[{"modelId":"gemini-4-hydrogen-low"}]}}}), flush=True)
    elif method == "session/set_model":
        seen["model"] = msg["params"]["modelId"]
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{}}), flush=True)
    elif method == "session/set_config_option":
        seen["cfg"] = (msg["params"]["configId"], msg["params"]["value"])
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{}}), flush=True)
    elif method == "session/prompt":
        assert "Be terse" in seen["sys"]
        assert seen["model"] == "gemini-4-hydrogen-low"
        assert seen["cfg"] == ("thought_level", "low")
        print(json.dumps({"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"options":[{"optionId":"allow-1","kind":"allow_once"},{"optionId":"rej-1","kind":"reject_once"}]}}), flush=True)
        perm_reply = json.loads(sys.stdin.readline())
        assert perm_reply["id"] == "perm-1"
        assert perm_reply["result"]["outcome"] == {"outcome":"selected","optionId":"rej-1"}
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-2","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"<think>hidden</think>"}}}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-2","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"po"}}}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-2","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ng"}}}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"stopReason":"end_turn","usage":{"inputTokens":12,"outputTokens":4,"cachedReadTokens":2}}}), flush=True)
        break
"#;
        let profile = mock_acp_profile(script, "gemini-4-hydrogen-low");
        let resp = chat_complete(
            &profile,
            "llm_test",
            &[
                ChatMessage {
                    role: "system".into(),
                    content: "Be terse".into(),
                },
                ChatMessage {
                    role: "user".into(),
                    content: "ping".into(),
                },
            ],
        )
        .await
        .unwrap();

        assert_eq!(resp.content, "pong");
        assert_eq!(resp.model, "gemini-4-hydrogen-low");
        assert_eq!(resp.finish_reason.as_deref(), Some("stop"));
        assert_eq!(resp.prompt_tokens, 12);
        assert_eq!(resp.completion_tokens, 4);
    }

    #[tokio::test]
    async fn generic_acp_prepends_system_skips_redundant_set_model_and_uses_discovered_config_ids()
    {
        let script = r#"
import sys, json
seen = {"methods": []}
for line in sys.stdin:
    msg = json.loads(line)
    mid = msg.get("id")
    method = msg.get("method")
    seen["methods"].append(method)
    if method == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1}}), flush=True)
    elif method == "session/new":
        assert "_meta" not in msg["params"]
        print(json.dumps({
            "jsonrpc":"2.0",
            "id":mid,
            "result":{
                "sessionId":"s-codex",
                "configOptions":[
                    {"id":"selected_model","category":"model","currentValue":"gpt-5-codex","options":[{"value":"gpt-5-codex"}]},
                    {"id":"reasoning_effort","category":"thought_level","currentValue":"medium","options":[{"value":"low"},{"value":"medium"},{"value":"high"}]}
                ]
            }
        }), flush=True)
    elif method == "session/set_config_option":
        seen["cfg"] = (msg["params"]["configId"], msg["params"]["value"])
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{}}), flush=True)
    elif method == "session/prompt":
        assert "session/set_model" not in seen["methods"]
        assert seen["cfg"] == ("reasoning_effort", "low")
        prompt_text = msg["params"]["prompt"][0]["text"]
        assert "[System Instructions]" in prompt_text
        assert "Be terse" in prompt_text
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-codex","update":{"sessionUpdate":"agent_message_chunk","content":[{"type":"text","text":"pong"}]}}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"stopReason":"end_turn"}}), flush=True)
        break
"#;
        let profile = mock_acp_profile(script, "gpt-5-codex");
        let resp = chat_complete(
            &profile,
            "llm_test",
            &[
                ChatMessage {
                    role: "system".into(),
                    content: "Be terse".into(),
                },
                ChatMessage {
                    role: "user".into(),
                    content: "ping".into(),
                },
            ],
        )
        .await
        .unwrap();
        assert_eq!(resp.content, "pong");
        assert_eq!(resp.model, "gpt-5-codex");
    }

    #[tokio::test]
    async fn authenticate_invokes_interactive_chatgpt_method() {
        let script = r#"
import sys, json
for line in sys.stdin:
    msg = json.loads(line)
    mid = msg["id"]
    if msg["method"] == "initialize":
        print(json.dumps({
            "jsonrpc":"2.0",
            "id":mid,
            "result":{
                "protocolVersion":1,
                "authMethods":[
                    {"id":"openai-api-key","name":"Use OPENAI_API_KEY"},
                    {"id":"chatgpt","name":"Login with ChatGPT"}
                ]
            }
        }), flush=True)
    elif msg["method"] == "authenticate":
        assert msg["params"]["methodId"] == "chatgpt"
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{}}), flush=True)
        break
"#;
        let msg = authenticate(&mock_acp_profile(script, "default"))
            .await
            .unwrap();
        assert!(msg.contains("Login with ChatGPT"));
    }

    #[test]
    fn resolve_acp_command_preserves_empty_args_for_non_agy_commands() {
        let mut profile = mock_acp_profile("", "default");
        profile.acp_command = Some("python3".into());
        profile.acp_args = Vec::new();
        let (_exe, args, _path) = resolve_acp_command(&profile, AcpAgentKind::Generic).unwrap();
        assert!(
            args.is_empty(),
            "expected no injected 'acp' arg, got {args:?}"
        );
    }

    #[test]
    fn resolve_acp_command_defaults_agy_args_when_empty() {
        let mut profile = mock_acp_profile("", "default");
        profile.acp_command = Some("/bin/sh".into());
        profile.acp_args = Vec::new();
        let (_exe, args, _path) = resolve_acp_command(&profile, AcpAgentKind::Generic).unwrap();
        assert!(args.is_empty());

        assert_eq!(
            AcpAgentKind::detect(
                "npx",
                &["-y".into(), "@agentclientprotocol/codex-acp".into()]
            ),
            AcpAgentKind::Codex
        );
        assert_eq!(
            AcpAgentKind::detect(
                "npx",
                &["-y".into(), "@agentclientprotocol/claude-agent-acp".into()]
            ),
            AcpAgentKind::Claude
        );
        assert_eq!(
            AcpAgentKind::detect("gemini", &["--experimental-acp".into()]),
            AcpAgentKind::Gemini
        );
        assert_eq!(
            AcpAgentKind::detect("opencode", &["acp".into()]),
            AcpAgentKind::OpenCode
        );
        assert_eq!(AcpAgentKind::detect("pi-acp", &[]), AcpAgentKind::Pi);
    }

    #[test]
    fn windows_cmd_line_quotes_paths_and_npx_args() {
        let exe = PathBuf::from(r"C:\Program Files\nodejs\npx.cmd");
        let args = vec![
            "-y".to_string(),
            "@agentclientprotocol/codex-acp".to_string(),
        ];
        assert!(is_windows_batch_script(&exe));
        assert!(!is_windows_batch_script(Path::new("codex-acp.exe")));
        assert_eq!(
            windows_cmd_line(&exe, &args),
            r#""C:\Program Files\nodejs\npx.cmd" -y @agentclientprotocol/codex-acp"#
        );
    }

    #[tokio::test]
    async fn missing_acp_command_returns_actionable_error() {
        let mut profile = mock_acp_profile("", "default");
        profile.acp_command = Some("litfolio-definitely-missing-acp-bin".into());
        let err = list_models(&profile).await.unwrap_err().to_string();
        assert!(err.contains("agy"));
        assert!(err.contains("codex-acp"));
        assert!(err.contains("litfolio-definitely-missing-acp-bin"));
    }

    #[tokio::test]
    #[ignore = "requires local agy CLI and signed-in Google account"]
    async fn live_agy_acp_roundtrip() {
        let profile = LlmProfile {
            name: "live-agy-acp".into(),
            provider: LlmProvider::Acp,
            base_url: String::new(),
            api_key: String::new(),
            acp_command: Some("agy".into()),
            acp_args: vec!["acp".into()],
            chat_model: "gemini-4-hydrogen-low".into(),
            embed_model: None,
            max_tokens: 1024,
            temperature: 0.3,
            thinking_mode: ThinkingMode::Auto,
            thinking_format: ThinkingFormat::Omit,
            reasoning_effort: ReasoningEffort::Low,
        };
        let models = list_models(&profile).await.expect("list live agy models");
        assert!(!models.is_empty(), "expected non-empty agy model list");
        let resp = chat_complete(
            &profile,
            "llm_test",
            &[
                ChatMessage {
                    role: "system".into(),
                    content: "Reply with the single word: pong".into(),
                },
                ChatMessage {
                    role: "user".into(),
                    content: "ping".into(),
                },
            ],
        )
        .await
        .expect("live agy acp chat_complete");
        assert!(
            resp.content.to_ascii_lowercase().contains("pong"),
            "unexpected reply: {}",
            resp.content
        );
    }
}
