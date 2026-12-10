//! llm_client.rs — Minimal OpenAI-compatible chat client (`/chat/completions`).
//!
//! Works with OpenAI, OpenRouter, Azure, and local servers (llama.cpp, Ollama,
//! vLLM) by changing `base_url`. To benefit from server-side prompt caching,
//! callers should keep any fixed system/few-shot block as a byte-identical
//! leading prefix and place variable content (e.g. the email) at the tail.
//! `HttpLlmClient` implements the `LlmClient` trait, which tests replace with a mock.

use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// One chat message. `role` is "system" | "user" | "assistant".
#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        ChatMessage { role: "system".into(), content: content.into() }
    }
    pub fn user(content: impl Into<String>) -> Self {
        ChatMessage { role: "user".into(), content: content.into() }
    }
}

/// Per-call options.
#[derive(Debug, Clone)]
pub struct ChatOptions {
    pub model: String,
    pub max_tokens: i32,
    pub temperature: f64,
    /// When true, request a JSON-object response (`response_format`).
    pub json: bool,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    max_tokens: i32,
    temperature: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<ResponseFormat>,
    /// OpenRouter only: no reasoning, so the whole budget goes to the answer. Other services are
    /// not sent the field, since some refuse arguments they do not know.
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<serde_json::Value>,
}

#[derive(Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    #[serde(default)]
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    #[serde(default)]
    message: Option<ChatChoiceMessage>,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    /// Null when a reasoning model spent the whole budget before answering.
    #[serde(default)]
    content: Option<String>,
}

/// The smallest answer budget asked for: a reasoning model can spend a small one before it answers.
const MIN_TOKENS: i32 = 256;
/// The budget of the one retry after an answer cut off before any text.
const RETRY_TOKENS: i32 = 2048;

/// What one reply holds: the answer, or that the budget ran out before any text.
#[derive(Debug, PartialEq)]
enum Reply {
    Text(String),
    CutOff,
}

/// Read a reply body. Errors are short sentences, never the body itself, which can quote the mail.
fn parse_reply(text: &str) -> Result<Reply, String> {
    let parsed: ChatResponse = serde_json::from_str(text).map_err(|_| "The AI service's answer could not be read.".to_string())?;
    let choice = parsed.choices.into_iter().next().ok_or("The AI service gave no answer.")?;
    let content = choice.message.and_then(|m| m.content).unwrap_or_default();
    if content.trim().is_empty() && choice.finish_reason.as_deref() == Some("length") {
        return Ok(Reply::CutOff);
    }
    Ok(Reply::Text(content))
}

/// Abstraction over a chat-completion backend so callers (e.g. the
/// classification service) can be unit-tested against a mock without a live
/// endpoint. Object-safe: the method returns a boxed `Send` future rather than
/// using `async fn`, so `&dyn LlmClient` works and spawned tasks stay `Send`.
pub trait LlmClient: Send + Sync {
    fn complete<'a>(
        &'a self,
        messages: &'a [ChatMessage],
        opts: &'a ChatOptions,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;
}

impl LlmClient for HttpLlmClient {
    fn complete<'a>(
        &'a self,
        messages: &'a [ChatMessage],
        opts: &'a ChatOptions,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(self.chat(messages, opts))
    }
}

/// A failed reply in one short line: the service's own error message where it gives one, otherwise
/// the status reason. Never the body, which can be long and can quote the mail.
pub(crate) fn error_detail(status: reqwest::StatusCode, body: &str) -> String {
    let message = serde_json::from_str::<serde_json::Value>(body).ok()
        .and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(str::to_string));
    match message {
        Some(m) if !m.trim().is_empty() => m.chars().take(200).collect(),
        _ => status.canonical_reason().unwrap_or("error").to_string(),
    }
}

/// How long a message whose reading failed is left alone, so a failing service is not asked about it on
/// every opening or every sync.
const FAILURE_PAUSE: Duration = Duration::from_secs(30 * 60);

fn failures() -> &'static std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>> {
    static MAP: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> = std::sync::OnceLock::new();
    MAP.get_or_init(Default::default)
}

/// Whether a reading under `key` failed within the pause.
pub fn failed_lately(key: &str) -> bool {
    failures().lock().map(|m| m.get(key).is_some_and(|t| t.elapsed() < FAILURE_PAUSE)).unwrap_or(false)
}

/// Note that a reading under `key` failed now.
pub fn note_failure(key: &str) {
    if let Ok(mut m) = failures().lock() {
        m.retain(|_, t| t.elapsed() < FAILURE_PAUSE);
        m.insert(key.to_string(), std::time::Instant::now());
    }
}

/// OpenAI-compatible HTTP client.
pub struct HttpLlmClient {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl HttpLlmClient {
    pub fn new(base_url: &str, api_key: &str) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            // Cloudflare-fronted providers answer 403 to requests without one.
            .user_agent(crate::identity::http_user_agent())
            .build()
            .map_err(|e| format!("failed to build HTTP client: {e}"))?;
        Ok(HttpLlmClient {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: api_key.to_string(),
        })
    }

    /// Send a chat completion and return the first choice's text content. An answer cut off before
    /// any text is asked for once more with a larger budget.
    pub async fn chat(&self, messages: &[ChatMessage], opts: &ChatOptions) -> Result<String, String> {
        let first = opts.max_tokens.max(MIN_TOKENS);
        match self.chat_once(messages, opts, first).await? {
            Reply::Text(t) => Ok(t),
            Reply::CutOff => match self.chat_once(messages, opts, first.max(RETRY_TOKENS / 2) * 2).await? {
                Reply::Text(t) => Ok(t),
                Reply::CutOff => Err("The AI service used its whole answer budget before answering.".into()),
            },
        }
    }

    async fn chat_once(&self, messages: &[ChatMessage], opts: &ChatOptions, max_tokens: i32) -> Result<Reply, String> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = ChatRequest {
            model: &opts.model,
            messages,
            max_tokens,
            temperature: opts.temperature,
            response_format: if opts.json {
                Some(ResponseFormat { kind: "json_object".into() })
            } else {
                None
            },
            reasoning: self.base_url.contains("openrouter.ai").then(|| serde_json::json!({ "enabled": false })),
        };

        let mut req = self.http.post(&url).json(&body);
        // Local servers (llama.cpp/Ollama) need no key; only send when set.
        if !self.api_key.is_empty() {
            req = req.bearer_auth(&self.api_key);
        }

        let resp = req.send().await.map_err(|e| format!("The AI service could not be reached: {}", e.without_url()))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|_| "The AI service's answer could not be read.".to_string())?;
        if !status.is_success() {
            return Err(format!("The AI service refused the request ({}): {}", status.as_u16(), error_detail(status, &text)));
        }
        parse_reply(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_that_fills_the_budget_is_a_cut_off_not_a_parse_error() {
        let body = r#"{"id":"x","choices":[{"index":0,"finish_reason":"length","message":{"role":"assistant","content":null,"reasoning":"thinking","reasoning_details":[{"type":"reasoning.text","text":"thinking"}]}}],"usage":{"completion_tokens":400,"completion_tokens_details":{"reasoning_tokens":400}}}"#;
        assert_eq!(parse_reply(body), Ok(Reply::CutOff));
        let answered = r#"{"choices":[{"finish_reason":"stop","message":{"content":"yes"}}]}"#;
        assert_eq!(parse_reply(answered), Ok(Reply::Text("yes".into())));
        assert_eq!(parse_reply("not json"), Err("The AI service's answer could not be read.".into()));
    }
}
