use std::{fmt, sync::Arc};

use async_trait::async_trait;
use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;

use super::{
    config::Config,
    types::{
        ChatMessage, ChatRequest, ChatResponse, ChatRole, LlmError, TokenUsage, ToolCall,
        ToolChoice, ToolDefinition,
    },
};

const DEFAULT_LLM_CONCURRENCY: usize = 2;

#[async_trait]
pub trait LlmChatClient: Send + Sync {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, LlmError>;

    fn model(&self) -> &str;

    fn max_turns(&self) -> u32;

    fn max_tokens(&self) -> u32;
}

pub struct OpenAiCompatClient {
    config: Config,
    http: reqwest::Client,
    permits: Arc<Semaphore>,
}

impl fmt::Debug for OpenAiCompatClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatClient")
            .field("config", &self.config)
            .finish()
    }
}

impl OpenAiCompatClient {
    pub fn new(config: Config) -> Result<Self, LlmError> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| LlmError::Transport(error.without_url().to_string()))?;

        Ok(Self {
            config,
            http,
            permits: Arc::new(Semaphore::new(DEFAULT_LLM_CONCURRENCY)),
        })
    }

    fn endpoint(&self) -> String {
        format!(
            "{}/chat/completions",
            self.config.base_url.as_str().trim_end_matches('/')
        )
    }
}

#[async_trait]
impl LlmChatClient for OpenAiCompatClient {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, LlmError> {
        let _permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(|_| LlmError::Transport("client semaphore closed".to_owned()))?;

        let wire_req = build_wire_request(&self.config, request);
        let mut req = self.http.post(self.endpoint()).json(&wire_req);
        if let Some(key) = &self.config.api_key {
            req = req.bearer_auth(key.expose());
        }

        let response = req.send().await.map_err(|error| {
            if error.is_timeout() {
                LlmError::Timeout
            } else {
                LlmError::Transport(error.without_url().to_string())
            }
        })?;

        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            let retry_after_seconds = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            return Err(LlmError::RateLimited {
                retry_after_seconds,
            });
        }
        if !status.is_success() {
            let err_bytes = response.bytes().await.unwrap_or_default();
            let lossy = String::from_utf8_lossy(&err_bytes);
            let snippet: String = lossy.chars().take(512).collect();
            tracing::warn!(
                status = status.as_u16(),
                body = %snippet,
                "llm upstream returned error status"
            );
            return Err(LlmError::UpstreamStatus {
                status: status.as_u16(),
            });
        }

        let body = response
            .bytes()
            .await
            .map_err(|error| LlmError::Transport(error.without_url().to_string()))?;

        parse_wire_response(&body, &self.config.model)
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

#[derive(Serialize)]
struct WireChatRequest<'a> {
    model: &'a str,
    messages: Vec<WireMessage<'a>>,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<WireTool<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<Value>,
}

#[derive(Serialize)]
struct WireMessage<'a> {
    role: ChatRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<WireToolCallOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extra_content: Option<&'a Value>,
}

#[derive(Serialize)]
struct WireToolCallOut {
    id: String,
    #[serde(rename = "type")]
    kind: &'static str,
    function: WireFunctionOut,
    #[serde(skip_serializing_if = "Option::is_none")]
    extra_content: Option<Value>,
}

#[derive(Serialize)]
struct WireFunctionOut {
    name: String,
    arguments: String,
}

#[derive(Serialize)]
struct WireTool<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    function: WireToolFunction<'a>,
}

#[derive(Serialize)]
struct WireToolFunction<'a> {
    name: &'a str,
    description: &'a str,
    parameters: &'a Value,
}

fn build_wire_request<'a>(config: &'a Config, request: &'a ChatRequest) -> WireChatRequest<'a> {
    let max_tokens = request.max_tokens.map_or(config.max_tokens, |requested| {
        requested.min(config.max_tokens)
    });

    let messages = request
        .messages
        .iter()
        .map(|msg| WireMessage {
            role: msg.role,
            content: msg.content.as_deref(),
            tool_calls: msg
                .tool_calls
                .iter()
                .map(|tc| WireToolCallOut {
                    id: tc.id.clone(),
                    kind: "function",
                    function: WireFunctionOut {
                        name: tc.name.clone(),
                        arguments: tc.arguments.to_string(),
                    },
                    extra_content: tc.extra_content.clone(),
                })
                .collect(),
            tool_call_id: msg.tool_call_id.as_deref(),
            extra_content: msg.extra_content.as_ref(),
        })
        .collect();

    let tools: Vec<WireTool<'a>> = request
        .tools
        .iter()
        .map(|t: &'a ToolDefinition| WireTool {
            kind: "function",
            function: WireToolFunction {
                name: &t.name,
                description: &t.description,
                parameters: &t.parameters,
            },
        })
        .collect();

    let tool_choice = if tools.is_empty() {
        None
    } else {
        request.tool_choice.as_ref().map(|choice| match choice {
            ToolChoice::Auto => Value::String("auto".to_owned()),
            ToolChoice::None => Value::String("none".to_owned()),
            ToolChoice::Required => Value::String("required".to_owned()),
            ToolChoice::Function(name) => serde_json::json!({
                "type": "function",
                "function": { "name": name }
            }),
        })
    };

    WireChatRequest {
        model: &config.model,
        messages,
        max_tokens,
        temperature: request.temperature,
        tools,
        tool_choice,
    }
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
    let wire: WireChatResponse = serde_json::from_slice(bytes)
        .map_err(|error| LlmError::MalformedResponse(error.to_string()))?;

    let choice = wire
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| LlmError::MalformedResponse("choices array is empty".to_owned()))?;

    let mut tool_calls = Vec::new();
    if let Some(raw_calls) = choice.message.tool_calls {
        for call in raw_calls {
            let trimmed = call.function.arguments.trim();
            let args: Value = if trimmed.is_empty() {
                Value::Object(serde_json::Map::new())
            } else {
                serde_json::from_str(trimmed).map_err(|error| LlmError::MalformedToolArguments {
                    tool_name: call.function.name.clone(),
                    detail: error.to_string(),
                })?
            };
            tool_calls.push(ToolCall {
                id: call.id,
                name: call.function.name,
                arguments: args,
                extra_content: call.extra_content,
            });
        }
    }

    let usage = wire
        .usage
        .map(|u| {
            let total = if u.total_tokens > 0 {
                u.total_tokens
            } else {
                u.prompt_tokens.saturating_add(u.completion_tokens)
            };
            TokenUsage {
                prompt_tokens: u.prompt_tokens,
                completion_tokens: u.completion_tokens,
                total_tokens: total,
            }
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::integrations::llm::config::LlmApiKey;

    fn test_config() -> Config {
        Config {
            base_url: "https://api.example.test/v1".parse().unwrap(),
            model: "gpt-4o-mini".to_owned(),
            api_key: Some(LlmApiKey::new("sk-secret-test".to_owned()).unwrap()),
            timeout: Duration::from_secs(10),
            max_turns: 6,
            max_tokens: 1024,
        }
    }

    #[test]
    fn client_debug_never_leaks_api_key() {
        let client = OpenAiCompatClient::new(test_config()).unwrap();
        let dbg = format!("{client:?}");
        assert!(!dbg.contains("sk-secret-test"));
        assert!(dbg.contains("<redacted>"));
    }

    #[test]
    fn wire_request_caps_max_tokens_and_encodes_tool_choice() {
        let cfg = test_config();
        let req = ChatRequest {
            messages: vec![ChatMessage::user("hello")],
            tools: vec![ToolDefinition {
                name: "finalize_playlist".to_owned(),
                description: "commit".to_owned(),
                parameters: serde_json::json!({"type": "object"}),
            }],
            tool_choice: Some(ToolChoice::Function("finalize_playlist".to_owned())),
            max_tokens: Some(99_999),
            temperature: Some(0.2),
        };

        let wire = build_wire_request(&cfg, &req);
        assert_eq!(wire.max_tokens, 1024);
        assert_eq!(
            wire.tool_choice,
            Some(serde_json::json!({
                "type": "function",
                "function": { "name": "finalize_playlist" }
            }))
        );
    }

    #[test]
    fn parses_tool_calls_usage_and_rejects_malformed_tool_arguments() {
        let ok_json = serde_json::json!({
            "model": "gpt-4o-mini",
            "choices": [{
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": "get_top_tracks",
                            "arguments": "{\"limit\":10}"
                        }
                    }]
                }
            }],
            "usage": {
                "prompt_tokens": 120,
                "completion_tokens": 35,
                "total_tokens": 155
            }
        });
        let parsed = parse_wire_response(ok_json.to_string().as_bytes(), "fallback").unwrap();
        assert_eq!(parsed.usage.prompt_tokens, 120);
        assert_eq!(parsed.usage.completion_tokens, 35);
        assert_eq!(parsed.usage.total_tokens, 155);
        assert_eq!(parsed.message.tool_calls[0].name, "get_top_tracks");
        assert_eq!(
            parsed.message.tool_calls[0].arguments,
            serde_json::json!({"limit": 10})
        );

        let bad_args = serde_json::json!({
            "choices": [{
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "tool_calls": [{
                        "id": "call_2",
                        "type": "function",
                        "function": {
                            "name": "finalize_playlist",
                            "arguments": "{not-valid-json"
                        }
                    }]
                }
            }]
        });
        assert!(matches!(
            parse_wire_response(bad_args.to_string().as_bytes(), "fallback"),
            Err(LlmError::MalformedToolArguments { tool_name, .. }) if tool_name == "finalize_playlist"
        ));
    }

    #[test]
    fn preserves_extra_content_across_tool_turns() {
        let cfg = test_config();
        let gem_resp = serde_json::json!({
            "model": "gemini-4-hydrogen",
            "choices": [{
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "content": null,
                    "extra_content": { "google": { "trace_id": "msg_trace_1" } },
                    "tool_calls": [{
                        "id": "call_gem_1",
                        "type": "function",
                        "extra_content": { "google": { "thought_signature": "sig_abc_123" } },
                        "function": {
                            "name": "search_library",
                            "arguments": "{\"query\":\"synth\"}"
                        }
                    }]
                }
            }]
        });

        let parsed =
            parse_wire_response(gem_resp.to_string().as_bytes(), "gemini-4-hydrogen").unwrap();
        assert_eq!(
            parsed.message.extra_content,
            Some(serde_json::json!({ "google": { "trace_id": "msg_trace_1" } }))
        );
        assert_eq!(
            parsed.message.tool_calls[0].extra_content,
            Some(serde_json::json!({ "google": { "thought_signature": "sig_abc_123" } }))
        );

        let next_req = ChatRequest {
            messages: vec![
                ChatMessage::user("late night synthwave"),
                parsed.message,
                ChatMessage::tool_result("call_gem_1", "{\"items\":[]}"),
            ],
            tools: Vec::new(),
            tool_choice: None,
            max_tokens: None,
            temperature: None,
        };
        let wire_value = serde_json::to_value(build_wire_request(&cfg, &next_req)).unwrap();

        // Standard messages without extra_content omit the field cleanly
        assert!(wire_value["messages"][0].get("extra_content").is_none());
        assert!(wire_value["messages"][2].get("extra_content").is_none());

        // Assistant message and tool call echo back exact provider extra_content
        assert_eq!(
            wire_value["messages"][1]["extra_content"],
            serde_json::json!({ "google": { "trace_id": "msg_trace_1" } })
        );
        assert_eq!(
            wire_value["messages"][1]["tool_calls"][0]["extra_content"],
            serde_json::json!({ "google": { "thought_signature": "sig_abc_123" } })
        );
    }
}
