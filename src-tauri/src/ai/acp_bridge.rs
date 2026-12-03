//! Ephemeral loopback OpenAI-compatible HTTP bridge backed by ACP.
//!
//! Lets the bundled `vendor/core` reading service talk to local ACP agents
//! (`agy acp`, etc.) using the existing `/api/host/config` OpenAI contract —
//! including SSE streaming and multimodal image blocks — without altering the
//! frozen sidecar binary.

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, RwLock};
use tokio_util::sync::CancellationToken;

use super::acp::{self, AcpCompletion, AcpPromptBlock};
use super::client::strip_think_tags;
use super::profile::{LlmProfile, ReasoningEffort};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

pub(crate) struct AcpLoopbackBridge {
    base_url: String,
    token: String,
    profile: Arc<RwLock<LlmProfile>>,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl AcpLoopbackBridge {
    pub(crate) async fn start(profile: LlmProfile) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("bind ACP loopback bridge listener")?;
        let addr = listener
            .local_addr()
            .context("read ACP loopback bridge local addr")?;
        let base_url = format!("http://{addr}/v1");
        let token = format!("litfolio-acp-{}", ulid::Ulid::new());
        let profile = Arc::new(RwLock::new(profile));
        let shutdown = CancellationToken::new();

        let accept_profile = Arc::clone(&profile);
        let accept_token = token.clone();
        let accept_shutdown = shutdown.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = accept_shutdown.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((socket, _)) = accepted else {
                            break;
                        };
                        let conn_profile = Arc::clone(&accept_profile);
                        let conn_token = accept_token.clone();
                        let conn_shutdown = accept_shutdown.clone();
                        tokio::spawn(async move {
                            let _ = handle_connection(socket, conn_profile, &conn_token, conn_shutdown).await;
                        });
                    }
                }
            }
        });

        Ok(Self {
            base_url,
            token,
            profile,
            shutdown,
            task,
        })
    }

    pub(crate) fn base_url(&self) -> &str {
        &self.base_url
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    pub(crate) async fn update_profile(&self, profile: LlmProfile) {
        *self.profile.write().await = profile;
    }
}

impl Drop for AcpLoopbackBridge {
    fn drop(&mut self) {
        self.shutdown.cancel();
        self.task.abort();
    }
}

struct AbortOnDrop(Option<tokio::task::JoinHandle<Result<AcpCompletion>>>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn handle_connection(
    mut socket: TcpStream,
    profile_lock: Arc<RwLock<LlmProfile>>,
    expected_token: &str,
    shutdown: CancellationToken,
) -> Result<()> {
    let req = match read_http_request(&mut socket).await {
        Ok(Some(req)) => req,
        Ok(None) => return Ok(()),
        Err((status, message)) => {
            write_json_error(&mut socket, status, &message).await?;
            return Ok(());
        }
    };

    let expected_auth = format!("Bearer {expected_token}");
    let provided_auth = req
        .headers
        .get("authorization")
        .map(String::as_str)
        .unwrap_or("");
    if provided_auth != expected_auth {
        write_json_error(&mut socket, "401 Unauthorized", "Unauthorized").await?;
        return Ok(());
    }

    let profile = profile_lock.read().await.clone();
    let path = req.path.split('?').next().unwrap_or(&req.path);

    match (req.method.as_str(), path) {
        ("GET", "/v1/models") | ("GET", "/models") => match acp::list_models(&profile).await {
            Ok(models) => {
                let data: Vec<Value> = models
                    .into_iter()
                    .map(|id| json!({ "id": id, "object": "model" }))
                    .collect();
                write_json_response(
                    &mut socket,
                    "200 OK",
                    &json!({ "object": "list", "data": data }),
                )
                .await?;
            }
            Err(err) => {
                write_json_error(&mut socket, "502 Bad Gateway", &format!("{err:#}")).await?;
            }
        },
        ("POST", "/v1/chat/completions") | ("POST", "/chat/completions") => {
            handle_chat_completions(&mut socket, profile, &req.body, shutdown).await?;
        }
        _ => {
            write_json_error(&mut socket, "404 Not Found", "Unsupported bridge endpoint").await?;
        }
    }

    Ok(())
}

async fn read_http_request(
    socket: &mut TcpStream,
) -> std::result::Result<Option<HttpRequest>, (&'static str, String)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err((
                "431 Request Header Fields Too Large",
                "HTTP headers too large".into(),
            ));
        }
        let n = socket
            .read(&mut chunk)
            .await
            .map_err(|e| ("400 Bad Request", format!("read request headers: {e}")))?;
        if n == 0 {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err((
                "400 Bad Request",
                "unexpected EOF while reading headers".into(),
            ));
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let mut body = buf.split_off(header_end);
    let header_text = String::from_utf8(buf).map_err(|_| {
        (
            "400 Bad Request",
            "invalid UTF-8 in HTTP headers".to_string(),
        )
    })?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| ("400 Bad Request", "missing HTTP request line".to_string()))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| ("400 Bad Request", "missing HTTP method".to_string()))?
        .to_ascii_uppercase();
    let path = parts
        .next()
        .ok_or_else(|| ("400 Bad Request", "missing HTTP target".to_string()))?
        .to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        return Err((
            "400 Bad Request",
            "chunked request body is not supported".into(),
        ));
    }

    let content_length = match headers.get("content-length") {
        Some(raw) => raw
            .parse::<usize>()
            .map_err(|_| ("400 Bad Request", "invalid Content-Length".to_string()))?,
        None => 0,
    };
    if content_length > MAX_BODY_BYTES {
        return Err((
            "413 Payload Too Large",
            "request body exceeds 32 MiB limit".into(),
        ));
    }

    if body.len() > content_length {
        body.truncate(content_length);
    }
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let to_read = remaining.min(chunk.len());
        let n = socket
            .read(&mut chunk[..to_read])
            .await
            .map_err(|e| ("400 Bad Request", format!("read request body: {e}")))?;
        if n == 0 {
            return Err((
                "400 Bad Request",
                "unexpected EOF while reading body".into(),
            ));
        }
        body.extend_from_slice(&chunk[..n]);
    }

    Ok(Some(HttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|idx| idx + 4)
}

#[derive(Debug, Deserialize)]
struct BridgeChatRequest {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    stream: Option<bool>,
    #[serde(default)]
    reasoning_effort: Option<String>,
    #[serde(default)]
    messages: Vec<BridgeMessage>,
}

#[derive(Debug, Deserialize)]
struct BridgeMessage {
    role: String,
    #[serde(default)]
    content: Value,
}

async fn handle_chat_completions(
    socket: &mut TcpStream,
    mut profile: LlmProfile,
    body: &[u8],
    shutdown: CancellationToken,
) -> Result<()> {
    let req: BridgeChatRequest = match serde_json::from_slice(body) {
        Ok(req) => req,
        Err(err) => {
            write_json_error(
                socket,
                "400 Bad Request",
                &format!("invalid JSON body: {err}"),
            )
            .await?;
            return Ok(());
        }
    };

    if let Some(model) = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "default")
    {
        profile.chat_model = model.to_string();
    }
    if let Some(effort) = req
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match effort.to_ascii_lowercase().as_str() {
            "low" => profile.reasoning_effort = ReasoningEffort::Low,
            "medium" => profile.reasoning_effort = ReasoningEffort::Medium,
            "high" => profile.reasoning_effort = ReasoningEffort::High,
            _ => {}
        }
    }

    let (system_prompt, blocks) = match convert_messages(&req.messages) {
        Ok(converted) => converted,
        Err(err) => {
            write_json_error(socket, "400 Bad Request", &format!("{err:#}")).await?;
            return Ok(());
        }
    };

    if req.stream == Some(true) {
        stream_sse_completion(socket, profile, system_prompt, blocks, shutdown).await
    } else {
        non_stream_completion(socket, profile, system_prompt, blocks).await
    }
}

fn convert_messages(messages: &[BridgeMessage]) -> Result<(Option<String>, Vec<AcpPromptBlock>)> {
    let mut system_parts = Vec::new();
    let mut turns: Vec<(&str, String)> = Vec::new();
    let mut images: Vec<AcpPromptBlock> = Vec::new();

    for msg in messages {
        let (text, msg_images) = extract_message_parts(&msg.content)?;
        if msg.role.eq_ignore_ascii_case("system") {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                system_parts.push(trimmed.to_string());
            }
            continue;
        }
        if !text.is_empty() {
            turns.push((msg.role.as_str(), text));
        }
        images.extend(msg_images);
    }

    let prompt_text = match turns.as_slice() {
        [] => String::new(),
        [(role, text)] if role.eq_ignore_ascii_case("user") => text.clone(),
        many => many
            .iter()
            .map(|(role, text)| {
                let label = if role.eq_ignore_ascii_case("assistant") {
                    "Assistant"
                } else {
                    "User"
                };
                format!("{label}:\n{text}")
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
    };

    let mut blocks = Vec::new();
    if !prompt_text.is_empty() || images.is_empty() {
        blocks.push(AcpPromptBlock::Text { text: prompt_text });
    }
    blocks.extend(images);

    let system_prompt = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };
    Ok((system_prompt, blocks))
}

fn extract_message_parts(content: &Value) -> Result<(String, Vec<AcpPromptBlock>)> {
    match content {
        Value::Null => Ok((String::new(), Vec::new())),
        Value::String(text) => Ok((text.clone(), Vec::new())),
        Value::Array(items) => {
            let mut texts = Vec::new();
            let mut images = Vec::new();
            for item in items {
                let Some(kind) = item.get("type").and_then(Value::as_str) else {
                    continue;
                };
                match kind {
                    "text" | "input_text" => {
                        if let Some(text) = item.get("text").and_then(Value::as_str) {
                            if !text.is_empty() {
                                texts.push(text.to_string());
                            }
                        }
                    }
                    "image_url" | "input_image" => {
                        let url = item
                            .get("image_url")
                            .and_then(|v| v.get("url").or(Some(v)))
                            .and_then(Value::as_str)
                            .or_else(|| item.get("url").and_then(Value::as_str))
                            .ok_or_else(|| anyhow!("missing image URL in content part"))?;
                        images.push(parse_data_image_url(url)?);
                    }
                    _ => {}
                }
            }
            Ok((texts.join("\n"), images))
        }
        other => Err(anyhow!("unsupported message content shape: {other}")),
    }
}

fn parse_data_image_url(url: &str) -> Result<AcpPromptBlock> {
    let rest = url
        .strip_prefix("data:")
        .ok_or_else(|| anyhow!("ACP bridge only accepts base64 data: image URLs"))?;
    let (mime_type, raw_data) = rest
        .split_once(";base64,")
        .ok_or_else(|| anyhow!("image data URL must be base64-encoded"))?;
    let mime_type = mime_type.trim();
    if !mime_type.starts_with("image/") || mime_type.len() <= "image/".len() {
        return Err(anyhow!("invalid image MIME type `{mime_type}`"));
    }
    let cleaned: String = raw_data
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty()
        || !cleaned
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    {
        return Err(anyhow!("invalid base64 image payload"));
    }
    Ok(AcpPromptBlock::Image {
        mime_type: mime_type.to_string(),
        data: cleaned,
    })
}

async fn stream_sse_completion(
    socket: &mut TcpStream,
    profile: LlmProfile,
    system_prompt: Option<String>,
    blocks: Vec<AcpPromptBlock>,
    shutdown: CancellationToken,
) -> Result<()> {
    let header = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream; charset=utf-8\r\n",
        "Cache-Control: no-cache\r\n",
        "Connection: close\r\n\r\n"
    );
    socket.write_all(header.as_bytes()).await?;
    socket.flush().await?;

    let stream_model =
        if profile.chat_model.trim().is_empty() || profile.chat_model.trim() == "default" {
            acp::default_model_label(&profile).to_string()
        } else {
            profile.chat_model.trim().to_string()
        };

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let acp_handle = tokio::spawn(async move {
        acp::stream_prompt(&profile, system_prompt, blocks, move |chunk| {
            tx.send(chunk.to_string())
                .map_err(|_| anyhow!("ACP bridge client disconnected"))
        })
        .await
    });
    let mut guard = AbortOnDrop(Some(acp_handle));

    loop {
        tokio::select! {
            () = shutdown.cancelled() => {
                return Ok(());
            }
            maybe_chunk = rx.recv() => {
                let Some(chunk) = maybe_chunk else {
                    break;
                };
                let frame = json!({
                    "id": "chatcmpl-acp",
                    "object": "chat.completion.chunk",
                    "model": stream_model,
                    "choices": [{
                        "index": 0,
                        "delta": { "content": chunk },
                        "finish_reason": Value::Null,
                    }]
                });
                if write_sse_json(socket, &frame).await.is_err() {
                    return Ok(());
                }
            }
        }
    }

    let Some(handle) = guard.0.take() else {
        return Ok(());
    };
    match handle.await {
        Ok(Ok(done)) => {
            let finish_reason = if done.finish_reason.as_deref().is_some_and(|r| {
                r.eq_ignore_ascii_case("length") || r.eq_ignore_ascii_case("max_tokens")
            }) {
                "length"
            } else {
                "stop"
            };
            if done.content.trim().is_empty() && finish_reason != "length" {
                let err_frame = json!({
                    "error": { "message": "ACP model returned no final answer" }
                });
                let _ = write_sse_json(socket, &err_frame).await;
                let _ = write_sse_done(socket).await;
                return Ok(());
            }
            let total = done
                .usage
                .prompt_tokens
                .saturating_add(done.usage.completion_tokens);
            let final_frame = json!({
                "id": "chatcmpl-acp",
                "object": "chat.completion.chunk",
                "model": done.model,
                "choices": [{
                    "index": 0,
                    "delta": {},
                    "finish_reason": finish_reason,
                }],
                "usage": {
                    "prompt_tokens": done.usage.prompt_tokens,
                    "completion_tokens": done.usage.completion_tokens,
                    "total_tokens": total,
                    "prompt_tokens_details": {
                        "cached_tokens": done.usage.cached_tokens,
                    }
                }
            });
            let _ = write_sse_json(socket, &final_frame).await;
            let _ = write_sse_done(socket).await;
        }
        Ok(Err(err)) => {
            let err_frame = json!({
                "error": { "message": format!("{err:#}") }
            });
            let _ = write_sse_json(socket, &err_frame).await;
            let _ = write_sse_done(socket).await;
        }
        Err(join_err) => {
            let err_frame = json!({
                "error": { "message": format!("ACP task aborted: {join_err}") }
            });
            let _ = write_sse_json(socket, &err_frame).await;
            let _ = write_sse_done(socket).await;
        }
    }
    Ok(())
}

async fn non_stream_completion(
    socket: &mut TcpStream,
    profile: LlmProfile,
    system_prompt: Option<String>,
    blocks: Vec<AcpPromptBlock>,
) -> Result<()> {
    match acp::stream_prompt(&profile, system_prompt, blocks, |_| Ok(())).await {
        Ok(done) => {
            let content = strip_think_tags(&done.content);
            let finish_reason = done.finish_reason.as_deref().unwrap_or("stop");
            if content.is_empty()
                && !finish_reason.eq_ignore_ascii_case("length")
                && !finish_reason.eq_ignore_ascii_case("max_tokens")
            {
                write_json_error(
                    socket,
                    "502 Bad Gateway",
                    "ACP model returned no final answer",
                )
                .await?;
                return Ok(());
            }
            let total = done
                .usage
                .prompt_tokens
                .saturating_add(done.usage.completion_tokens);
            let body = json!({
                "id": "chatcmpl-acp",
                "object": "chat.completion",
                "model": done.model,
                "choices": [{
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": content,
                    },
                    "finish_reason": finish_reason,
                }],
                "usage": {
                    "prompt_tokens": done.usage.prompt_tokens,
                    "completion_tokens": done.usage.completion_tokens,
                    "total_tokens": total,
                    "prompt_tokens_details": {
                        "cached_tokens": done.usage.cached_tokens,
                    }
                }
            });
            write_json_response(socket, "200 OK", &body).await
        }
        Err(err) => write_json_error(socket, "502 Bad Gateway", &format!("{err:#}")).await,
    }
}

async fn write_sse_json(socket: &mut TcpStream, value: &Value) -> Result<()> {
    let payload = format!("data: {}\n\n", serde_json::to_string(value)?);
    socket.write_all(payload.as_bytes()).await?;
    socket.flush().await?;
    Ok(())
}

async fn write_sse_done(socket: &mut TcpStream) -> Result<()> {
    socket.write_all(b"data: [DONE]\n\n").await?;
    socket.flush().await?;
    Ok(())
}

async fn write_json_error(socket: &mut TcpStream, status: &str, message: &str) -> Result<()> {
    write_json_response(socket, status, &json!({ "error": { "message": message } })).await
}

async fn write_json_response(socket: &mut TcpStream, status: &str, body: &Value) -> Result<()> {
    let encoded = serde_json::to_vec(body)?;
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        encoded.len()
    );
    socket.write_all(headers.as_bytes()).await?;
    socket.write_all(&encoded).await?;
    socket.flush().await?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::ai::profile::{LlmProvider, ThinkingFormat, ThinkingMode};

    fn mock_bridge_profile(script: &str) -> LlmProfile {
        LlmProfile {
            name: "acp-bridge-test".into(),
            provider: LlmProvider::Acp,
            base_url: String::new(),
            api_key: String::new(),
            acp_command: Some("python3".into()),
            acp_args: vec!["-u".into(), "-c".into(), script.into()],
            chat_model: "gemini-4-neon-high".into(),
            embed_model: None,
            max_tokens: 1024,
            temperature: 0.3,
            thinking_mode: ThinkingMode::Auto,
            thinking_format: ThinkingFormat::Omit,
            reasoning_effort: ReasoningEffort::Auto,
        }
    }

    #[tokio::test]
    async fn bridge_requires_bearer_token_and_lists_models() {
        let script = r#"
import sys, json
for line in sys.stdin:
    msg = json.loads(line)
    mid = msg["id"]
    if msg["method"] == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1,"agentCapabilities":{"_meta":{"antigravity":{"systemPrompt":{"append":True}}}}}}), flush=True)
    elif msg["method"] == "session/new":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"sessionId":"s-1","models":{"currentModelId":"gemini-4-neon-high","availableModels":[{"modelId":"gemini-4-neon-high"},{"modelId":"gemini-4-carbon-low"}]}}}), flush=True)
        break
"#;
        let bridge = AcpLoopbackBridge::start(mock_bridge_profile(script))
            .await
            .unwrap();
        let client = reqwest::Client::new();

        let unauth = client
            .get(format!("{}/models", bridge.base_url()))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        let ok = client
            .get(format!("{}/models", bridge.base_url()))
            .bearer_auth(bridge.token())
            .send()
            .await
            .unwrap();
        assert_eq!(ok.status(), reqwest::StatusCode::OK);
        let payload: Value = ok.json().await.unwrap();
        assert_eq!(payload["data"][0]["id"], "gemini-4-neon-high");
        assert_eq!(payload["data"][1]["id"], "gemini-4-carbon-low");
    }

    #[tokio::test]
    async fn bridge_streams_sse_and_forwards_multimodal_images() {
        let script = r#"
import sys, json
for line in sys.stdin:
    msg = json.loads(line)
    mid = msg.get("id")
    method = msg.get("method")
    if method == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1,"agentCapabilities":{"_meta":{"antigravity":{"systemPrompt":{"append":True}}}}}}), flush=True)
    elif method == "session/new":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"sessionId":"s-img","models":{"currentModelId":"gemini-4-neon-high","availableModels":[{"modelId":"gemini-4-neon-high"}]}}}), flush=True)
    elif method in ("session/set_model", "session/set_config_option"):
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{}}), flush=True)
    elif method == "session/prompt":
        prompt = msg["params"]["prompt"]
        assert any(b["type"] == "text" and b["text"] == "describe page" for b in prompt)
        assert any(b["type"] == "image" and b["mimeType"] == "image/png" and b["data"] == "AAAA" for b in prompt)
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-img","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hel"}}}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-img","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"lo"}}}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"stopReason":"end_turn","usage":{"inputTokens":21,"outputTokens":2,"cachedReadTokens":5}}}), flush=True)
        break
"#;
        let bridge = AcpLoopbackBridge::start(mock_bridge_profile(script))
            .await
            .unwrap();
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("{}/chat/completions", bridge.base_url()))
            .bearer_auth(bridge.token())
            .json(&json!({
                "model": "gemini-4-neon-high",
                "stream": true,
                "messages": [{
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "describe page" },
                        { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
                    ]
                }]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let sse = resp.text().await.unwrap();
        assert!(sse.contains("\"content\":\"hel\""));
        assert!(sse.contains("\"content\":\"lo\""));
        assert!(sse.contains("\"finish_reason\":\"stop\""));
        assert!(sse.contains("\"cached_tokens\":5"));
        assert!(sse.contains("data: [DONE]"));
    }
}
