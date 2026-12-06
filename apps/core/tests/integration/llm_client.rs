//! Fake OpenAI-compatible HTTP server tests for `integrations::llm`.
//!
//! Verifies multi-turn tool calls, token usage accounting, 429 rate-limit,
//! 500 upstream error, timeout, malformed tool arguments JSON, and strict
//! API-key redaction across errors and debug representations.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use whio_core::integrations::llm::{
    ChatMessage, ChatRequest, Config, LlmApiKey, LlmChatClient, LlmError, OpenAiCompatClient,
    TokenUsage, ToolChoice, ToolDefinition,
};

const SECRET_KEY: &str = "sk-whio-test-secret-never-leak-987654";

#[derive(Clone, Copy)]
enum Mode {
    MultiTurnTools,
    RateLimited,
    ServerError,
    Slow,
    MalformedToolArgs,
}

#[derive(Clone)]
struct FakeLlmState {
    mode: Mode,
    calls: Arc<AtomicUsize>,
    saw_auth_header: Arc<AtomicUsize>,
}

async fn chat_completions(
    State(state): State<FakeLlmState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let call_num = state.calls.fetch_add(1, Ordering::SeqCst) + 1;
    if headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        == Some(&format!("Bearer {SECRET_KEY}"))
    {
        state.saw_auth_header.fetch_add(1, Ordering::SeqCst);
    }

    match state.mode {
        Mode::MultiTurnTools => {
            if call_num == 1 {
                Json(json!({
                    "id": "chatcmpl-1",
                    "model": "gpt-4o-mini",
                    "choices": [{
                        "index": 0,
                        "finish_reason": "tool_calls",
                        "message": {
                            "role": "assistant",
                            "content": null,
                            "tool_calls": [{
                                "id": "call_abc",
                                "type": "function",
                                "function": {
                                    "name": "get_top_tracks",
                                    "arguments": "{\"limit\":5}"
                                }
                            }]
                        }
                    }],
                    "usage": {
                        "prompt_tokens": 100,
                        "completion_tokens": 25,
                        "total_tokens": 125
                    }
                }))
                .into_response()
            } else {
                let messages = body["messages"].as_array().unwrap();
                assert_eq!(messages.last().unwrap()["role"], "tool");
                assert_eq!(messages.last().unwrap()["tool_call_id"], "call_abc");
                Json(json!({
                    "id": "chatcmpl-2",
                    "model": "gpt-4o-mini",
                    "choices": [{
                        "index": 0,
                        "finish_reason": "stop",
                        "message": {
                            "role": "assistant",
                            "content": "Selected 5 tracks for your workout."
                        }
                    }],
                    "usage": {
                        "prompt_tokens": 160,
                        "completion_tokens": 18,
                        "total_tokens": 178
                    }
                }))
                .into_response()
            }
        }
        Mode::RateLimited => (
            StatusCode::TOO_MANY_REQUESTS,
            [(axum::http::header::RETRY_AFTER, "7")],
            Json(json!({"error": {"message": "rate limit exceeded"}})),
        )
            .into_response(),
        Mode::ServerError => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": {"message": "internal upstream failure"}})),
        )
            .into_response(),
        Mode::Slow => {
            tokio::time::sleep(Duration::from_millis(800)).await;
            Json(json!({"choices": []})).into_response()
        }
        Mode::MalformedToolArgs => Json(json!({
            "model": "gpt-4o-mini",
            "choices": [{
                "index": 0,
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_bad",
                        "type": "function",
                        "function": {
                            "name": "finalize_playlist",
                            "arguments": "{not valid json"
                        }
                    }]
                }
            }]
        }))
        .into_response(),
    }
}

async fn spawn_fake_llm(mode: Mode) -> (String, FakeLlmState, tokio::task::JoinHandle<()>) {
    let state = FakeLlmState {
        mode,
        calls: Arc::default(),
        saw_auth_header: Arc::default(),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(chat_completions))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (base, state, handle)
}

fn client_for(base: &str, timeout: Duration) -> OpenAiCompatClient {
    OpenAiCompatClient::new(Config {
        base_url: base.parse().unwrap(),
        model: "gpt-4o-mini".to_owned(),
        api_key: Some(LlmApiKey::new(SECRET_KEY.to_owned()).unwrap()),
        timeout,
        max_turns: 4,
        max_tokens: 512,
    })
    .unwrap()
}

fn sample_request() -> ChatRequest {
    ChatRequest {
        messages: vec![
            ChatMessage::system("You curate music playlists."),
            ChatMessage::user("Make a gym playlist."),
        ],
        tools: vec![ToolDefinition {
            name: "get_top_tracks".to_owned(),
            description: "List top tracks".to_owned(),
            parameters: json!({
                "type": "object",
                "properties": { "limit": { "type": "integer" } },
                "required": ["limit"]
            }),
        }],
        tool_choice: Some(ToolChoice::Auto),
        max_tokens: Some(256),
        temperature: Some(0.3),
    }
}

#[tokio::test]
async fn multi_turn_tool_loop_accumulates_usage_and_sends_bearer_auth() {
    let (base, state, server) = spawn_fake_llm(Mode::MultiTurnTools).await;
    let client = client_for(&base, Duration::from_secs(5));

    let mut req = sample_request();
    let mut total_usage = TokenUsage::default();

    let first = client.complete(&req).await.unwrap();
    total_usage.accumulate(first.usage);
    assert_eq!(first.message.tool_calls.len(), 1);
    assert_eq!(first.message.tool_calls[0].name, "get_top_tracks");
    assert_eq!(first.message.tool_calls[0].arguments, json!({"limit": 5}));

    let call_id = first.message.tool_calls[0].id.clone();
    req.messages.push(first.message);
    req.messages.push(ChatMessage::tool_result(
        call_id,
        json!({"tracks": ["c_01", "c_02"]}).to_string(),
    ));

    let second = client.complete(&req).await.unwrap();
    total_usage.accumulate(second.usage);
    assert!(second.message.tool_calls.is_empty());
    assert_eq!(
        second.message.content.as_deref(),
        Some("Selected 5 tracks for your workout.")
    );
    assert_eq!(total_usage.prompt_tokens, 260);
    assert_eq!(total_usage.completion_tokens, 43);
    assert_eq!(total_usage.total_tokens, 303);
    assert_eq!(state.saw_auth_header.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
async fn rate_limit_429_and_server_500_map_cleanly_without_leaking_key() {
    let (base_429, _, s1) = spawn_fake_llm(Mode::RateLimited).await;
    let client_429 = client_for(&base_429, Duration::from_secs(5));
    let err_429 = client_429.complete(&sample_request()).await.unwrap_err();
    assert_eq!(
        err_429,
        LlmError::RateLimited {
            retry_after_seconds: Some(7)
        }
    );
    assert!(!err_429.to_string().contains(SECRET_KEY));
    assert!(!format!("{client_429:?}").contains(SECRET_KEY));
    s1.abort();

    let (base_500, _, s2) = spawn_fake_llm(Mode::ServerError).await;
    let client_500 = client_for(&base_500, Duration::from_secs(5));
    let err_500 = client_500.complete(&sample_request()).await.unwrap_err();
    assert_eq!(err_500, LlmError::UpstreamStatus { status: 500 });
    assert!(!err_500.to_string().contains(SECRET_KEY));
    s2.abort();
}

#[tokio::test]
async fn timeout_and_malformed_tool_arguments_never_panic_or_leak_key() {
    let (base_slow, _, s1) = spawn_fake_llm(Mode::Slow).await;
    let client_slow = client_for(&base_slow, Duration::from_millis(150));
    let err_timeout = client_slow.complete(&sample_request()).await.unwrap_err();
    assert_eq!(err_timeout, LlmError::Timeout);
    assert!(!err_timeout.to_string().contains(SECRET_KEY));
    s1.abort();

    let (base_bad, _, s2) = spawn_fake_llm(Mode::MalformedToolArgs).await;
    let client_bad = client_for(&base_bad, Duration::from_secs(5));
    let err_bad = client_bad.complete(&sample_request()).await.unwrap_err();
    assert!(matches!(
        err_bad,
        LlmError::MalformedToolArguments { ref tool_name, .. } if tool_name == "finalize_playlist"
    ));
    assert!(!err_bad.to_string().contains(SECRET_KEY));
    s2.abort();
}
