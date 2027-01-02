//! OpenAI-compatible chat completions client with tool calling and retry backoff.

use std::{fmt, sync::Arc, time::Duration};

use async_trait::async_trait;
use reqwest::{StatusCode, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::Semaphore;

use crate::platform::config::{ConfigError, Vars, invalid, parse_timeout, secret};

pub mod client {
    pub use super::{LlmChatClient, OpenAiCompatClient};
}
pub mod config {
    pub use super::{Config, LlmApiKey, from_vars};
}
pub mod types {
    pub use super::{
        ChatMessage, ChatRequest, ChatResponse, ChatRole, LlmError, TokenUsage, ToolCall,
        ToolChoice, ToolDefinition,
    };
}

const DEFAULT_LLM_CONCURRENCY: usize = 2;
const MAX_RATE_LIMIT_RETRIES: u32 = 3;
const DEFAULT_RATE_LIMIT_BASE_DELAY: Duration = Duration::from_secs(5);
const MAX_RATE_LIMIT_DELAY: Duration = Duration::from_secs(60);

#[derive(Clone, PartialEq, Eq)]
pub struct LlmApiKey(String);

impl LlmApiKey {
    pub fn new(raw: String) -> Option<Self> {
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| Self(trimmed.to_owned()))
    }
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for LlmApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Clone)]
pub struct Config {
    pub base_url: Url,
    pub model: String,
    pub api_key: Option<LlmApiKey>,
    pub timeout: Duration,
    pub max_turns: u32,
    pub max_tokens: u32,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("base_url", &self.base_url.as_str())
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("timeout", &self.timeout)
            .field("max_turns", &self.max_turns)
            .field("max_tokens", &self.max_tokens)
            .finish()
    }
}

pub fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
    let enabled = match vars.get("WHIO_LLM_ENABLED") {
        Some(raw) => raw
            .parse()
            .map_err(|_| invalid("WHIO_LLM_ENABLED", raw, "must be true or false"))?,
        None => false,
    };
    if !enabled {
        return Ok(None);
    }
    let raw_url = vars.get("WHIO_LLM_BASE_URL").ok_or(ConfigError::Missing {
        name: "WHIO_LLM_BASE_URL",
    })?;
    let base_url = raw_url.parse::<Url>().map_err(|_| {
        invalid(
            "WHIO_LLM_BASE_URL",
            raw_url,
            "must be an absolute HTTP(S) URL",
        )
    })?;
    if !matches!(base_url.scheme(), "http" | "https") || base_url.host_str().is_none() {
        return Err(invalid(
            "WHIO_LLM_BASE_URL",
            raw_url,
            "must be an absolute HTTP(S) URL",
        ));
    }
    let raw_model = vars.get("WHIO_LLM_MODEL").ok_or(ConfigError::Missing {
        name: "WHIO_LLM_MODEL",
    })?;
    let model = raw_model.trim();
    if model.is_empty() || model.chars().count() > 200 {
        return Err(invalid(
            "WHIO_LLM_MODEL",
            raw_model,
            "must be 1 to 200 characters",
        ));
    }
    let api_key = secret(vars, "WHIO_LLM_API_KEY", "WHIO_LLM_API_KEY_FILE")?
        .map(|raw| {
            LlmApiKey::new(raw)
                .ok_or_else(|| invalid("WHIO_LLM_API_KEY", "<redacted>", "must not be blank"))
        })
        .transpose()?;
    let timeout = parse_timeout(vars, "WHIO_LLM_TIMEOUT", 30)?;
    if timeout > Duration::from_secs(300) {
        return Err(invalid(
            "WHIO_LLM_TIMEOUT",
            &timeout.as_secs().to_string(),
            "must be at most 300 seconds",
        ));
    }
    let max_turns = bounded_u32(vars, "WHIO_LLM_MAX_TURNS", 8, 1, 20)?;
    let max_tokens = bounded_u32(vars, "WHIO_LLM_MAX_TOKENS", 2048, 64, 32_768)?;
    Ok(Some(Config {
        base_url,
        model: model.to_owned(),
        api_key,
        timeout,
        max_turns,
        max_tokens,
    }))
}

fn bounded_u32(
    vars: &Vars,
    name: &'static str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<u32, ConfigError> {
    let Some(raw) = vars.get(name) else {
        return Ok(default);
    };
    let val = raw
        .parse::<u32>()
        .map_err(|_| invalid(name, raw, "must be a positive integer"))?;
    if !(min..=max).contains(&val) {
        return Err(invalid(name, raw, "is out of allowed range"));
    }
    Ok(val)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub extra_content: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    pub tool_call_id: Option<String>,
    pub extra_content: Option<Value>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
            extra_content: None,
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
            extra_content: None,
        }
    }
    pub fn assistant(content: Option<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self::assistant_with_extra(content, tool_calls, None)
    }
    pub fn assistant_with_extra(
        content: Option<String>,
        tool_calls: Vec<ToolCall>,
        extra_content: Option<Value>,
    ) -> Self {
        Self {
            role: ChatRole::Assistant,
            content,
            tool_calls,
            tool_call_id: None,
            extra_content,
        }
    }
    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Tool,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            extra_content: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolChoice {
    Auto,
    None,
    Required,
    Function(String),
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub tool_choice: Option<ToolChoice>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

impl TokenUsage {
    pub fn accumulate(&mut self, other: Self) {
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self
            .completion_tokens
            .saturating_add(other.completion_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatResponse {
    pub model: String,
    pub message: ChatMessage,
    pub finish_reason: Option<String>,
    pub usage: TokenUsage,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LlmError {
    #[error("llm integration is disabled")]
    Disabled,
    #[error("llm upstream rate-limited the request")]
    RateLimited { retry_after_seconds: Option<u64> },
    #[error("llm upstream returned HTTP {status}")]
    UpstreamStatus { status: u16 },
    #[error("llm request timed out")]
    Timeout,
    #[error("llm transport error: {0}")]
    Transport(String),
    #[error("llm returned malformed response: {0}")]
    MalformedResponse(String),
    #[error("llm returned malformed JSON arguments for tool `{tool_name}`: {detail}")]
    MalformedToolArguments { tool_name: String, detail: String },
    #[error("llm budget exceeded: {reason}")]
    BudgetExceeded { reason: String },
}

#[async_trait]
pub trait LlmChatClient: Send + Sync {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, LlmError>;
    fn model(&self) -> &str;
    fn max_turns(&self) -> u32;
    fn max_tokens(&self) -> u32;
}

#[derive(Debug)]
pub struct OpenAiCompatClient {
    config: Config,
    http: reqwest::Client,
    permits: Arc<Semaphore>,
}

impl OpenAiCompatClient {
    pub fn new(config: Config) -> Result<Self, LlmError> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| LlmError::Transport(e.without_url().to_string()))?;
        Ok(Self {
            config,
            http,
            permits: Arc::new(Semaphore::new(DEFAULT_LLM_CONCURRENCY)),
        })
    }
}

#[async_trait]
impl LlmChatClient for OpenAiCompatClient {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, LlmError> {
        let endpoint = format!(
            "{}/chat/completions",
            self.config.base_url.as_str().trim_end_matches('/')
        );
        let wire_req = build_wire_request(&self.config, request);
        for attempt in 0..=MAX_RATE_LIMIT_RETRIES {
            let response = {
                let _permit = Arc::clone(&self.permits)
                    .acquire_owned()
                    .await
                    .map_err(|_| LlmError::Transport("client semaphore closed".to_owned()))?;
                let mut req = self.http.post(&endpoint).json(&wire_req);
                if let Some(key) = &self.config.api_key {
                    req = req.bearer_auth(key.expose());
                }
                req.send().await.map_err(|e| {
                    if e.is_timeout() {
                        LlmError::Timeout
                    } else {
                        LlmError::Transport(e.without_url().to_string())
                    }
                })?
            };
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS {
                let retry_after = response
                    .headers()
                    .get(header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok());
                if attempt < MAX_RATE_LIMIT_RETRIES {
                    let delay = retry_after
                        .map(|s| Duration::from_secs(s.max(1)))
                        .unwrap_or_else(|| {
                            DEFAULT_RATE_LIMIT_BASE_DELAY.saturating_mul(1u32 << attempt.min(6))
                        })
                        .min(MAX_RATE_LIMIT_DELAY);
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(LlmError::RateLimited {
                    retry_after_seconds: retry_after,
                });
            }
            if !status.is_success() {
                return Err(LlmError::UpstreamStatus {
                    status: status.as_u16(),
                });
            }
            let body = response
                .bytes()
                .await
                .map_err(|e| LlmError::Transport(e.without_url().to_string()))?;
            return parse_wire_response(&body, &self.config.model);
        }
        unreachable!()
    }

    fn model(&self) -> &str {
        &self.config.model
    }
    fn max_turns(&self) -> u32 {
        self.config.max_turns
    }
    fn max_tokens(&self) -> u32 {
        self.config.max_tokens
    }
}

fn build_wire_request(config: &Config, req: &ChatRequest) -> Value {
    let max_tokens = req
        .max_tokens
        .map_or(config.max_tokens, |r| r.min(config.max_tokens));
    let messages: Vec<Value> = req
        .messages
        .iter()
        .map(|m| {
            let mut obj = serde_json::Map::new();
            obj.insert("role".into(), json!(m.role));
            if let Some(c) = &m.content {
                obj.insert("content".into(), json!(c));
            }
            if !m.tool_calls.is_empty() {
                let calls: Vec<Value> = m
                    .tool_calls
                    .iter()
                    .map(|tc| {
                        let mut c = json!({
                            "id": tc.id,
                            "type": "function",
                            "function": { "name": tc.name, "arguments": tc.arguments.to_string() },
                        });
                        if let Some(extra) = &tc.extra_content {
                            c["extra_content"] = extra.clone();
                        }
                        c
                    })
                    .collect();
                obj.insert("tool_calls".into(), Value::Array(calls));
            }
            if let Some(id) = &m.tool_call_id {
                obj.insert("tool_call_id".into(), json!(id));
            }
            if let Some(extra) = &m.extra_content {
                obj.insert("extra_content".into(), extra.clone());
            }
            Value::Object(obj)
        })
        .collect();
    let mut body = json!({ "model": config.model, "messages": messages, "max_tokens": max_tokens });
    if let Some(t) = req.temperature {
        body["temperature"] = json!(t);
    }
    if !req.tools.is_empty() {
        body["tools"] = Value::Array(
            req.tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": { "name": t.name, "description": t.description, "parameters": t.parameters },
                    })
                })
                .collect(),
        );
        if let Some(choice) = &req.tool_choice {
            body["tool_choice"] = match choice {
                ToolChoice::Auto => json!("auto"),
                ToolChoice::None => json!("none"),
                ToolChoice::Required => json!("required"),
                ToolChoice::Function(name) => {
                    json!({ "type": "function", "function": { "name": name } })
                }
            };
        }
    }
    body
}

#[derive(Deserialize)]
struct WireChatResponse {
    model: Option<String>,
    choices: Vec<WireChoice>,
    usage: Option<WireUsage>,
}
#[derive(Deserialize)]
struct WireChoice {
    message: WireMessageIn,
    finish_reason: Option<String>,
}
#[derive(Deserialize)]
struct WireMessageIn {
    content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<WireToolCallIn>>,
    #[serde(default)]
    extra_content: Option<Value>,
}
#[derive(Deserialize)]
struct WireToolCallIn {
    id: String,
    function: WireFunctionIn,
    #[serde(default)]
    extra_content: Option<Value>,
}
#[derive(Deserialize)]
struct WireFunctionIn {
    name: String,
    arguments: String,
}
#[derive(Deserialize)]
struct WireUsage {
    #[serde(default)]
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
    #[serde(default)]
    total_tokens: u32,
}

pub(crate) fn parse_wire_response(
    bytes: &[u8],
    fallback_model: &str,
) -> Result<ChatResponse, LlmError> {
    let wire: WireChatResponse =
        serde_json::from_slice(bytes).map_err(|e| LlmError::MalformedResponse(e.to_string()))?;
    let choice = wire
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| LlmError::MalformedResponse("choices array is empty".into()))?;
    let mut tool_calls = Vec::new();
    for call in choice.message.tool_calls.unwrap_or_default() {
        let trimmed = call.function.arguments.trim();
        let args = if trimmed.is_empty() {
            Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_str(trimmed).map_err(|e| LlmError::MalformedToolArguments {
                tool_name: call.function.name.clone(),
                detail: e.to_string(),
            })?
        };
        tool_calls.push(ToolCall {
            id: call.id,
            name: call.function.name,
            arguments: args,
            extra_content: call.extra_content,
        });
    }
    let usage = wire
        .usage
        .map(|u| TokenUsage {
            prompt_tokens: u.prompt_tokens,
            completion_tokens: u.completion_tokens,
            total_tokens: if u.total_tokens > 0 {
                u.total_tokens
            } else {
                u.prompt_tokens.saturating_add(u.completion_tokens)
            },
        })
        .unwrap_or_default();
    Ok(ChatResponse {
        model: wire
            .model
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| fallback_model.to_owned()),
        message: ChatMessage::assistant_with_extra(
            choice.message.content,
            tool_calls,
            choice.message.extra_content,
        ),
        finish_reason: choice.finish_reason,
        usage,
    })
}
