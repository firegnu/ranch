//! Only a short, sanitised description may cross the event or cursor boundary.
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)([a-z][a-z0-9+.-]*://)(?:[^\s/?#]*@)?([^\s?#]*)(?:[?#]\S*)?").unwrap()
});
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?ix)
        (?P<label>(?-u:\b)(?:[a-z0-9]+[_-])*(?:key|token|secret|password)["']?\s*[:=]\s*)
            (?:(?:bearer|basic)\s+)?(?:"[^"]*"?|'[^']*'?|[^\s",;']+)
        | (?:bearer|basic)\s+"?[^\s",;]+
        | (?-u:\b)(?:sk-[a-z0-9._~+/=-]+|akia[a-z0-9]{16}\b|glpat-[a-z0-9_-]+)
        | [a-z0-9_+/=-]{32,}"#,
    )
    .unwrap()
});
static STATUS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^\s*|\b(?:http(?:/\d(?:\.\d)?)?|(?:status|error)(?: code)?)[: =(]+)([45]\d\d)\b",
    )
    .unwrap()
});

fn http(status: u64) -> Option<&'static str> {
    match status {
        402 | 429 => Some("limit"),
        401 | 403 => Some("auth"),
        408 | 504 => Some("network"),
        400..=499 => Some("request"),
        500..=599 => Some("server"),
        _ => None,
    }
}

fn category(code: &Value, text: &str) -> &'static str {
    // Codex also encodes errors as {name: {http_status_code: ...}}.
    let (name, status) = match code.as_object().and_then(|o| o.iter().next()) {
        Some((name, data)) => (name.as_str(), data["http_status_code"].as_u64()),
        None => (code.as_str().unwrap_or_default(), code.as_u64()),
    };
    if let Some(category) = status.and_then(http) {
        return category;
    }
    match name.to_ascii_lowercase().as_str() {
        "rate_limit"
        | "rate_limit_error"
        | "ratelimiterror"
        | "billing_error"
        | "usage_limit_exceeded"
        | "session_budget_exceeded"
        | "rate_limit_exceeded" => "limit",
        name if name.ends_with("_spend_limit_exceeded") => "limit",
        "authentication_failed"
        | "authentication_error"
        | "authenticationerror"
        | "permission_denied"
        | "permission_error"
        | "permissiondeniederror"
        | "unauthorized"
        | "cloud_credential_error"
        | "account_on_hold"
        | "oauth_org_not_allowed"
        | "verification_required" => "auth",
        "network_error"
        | "timeout"
        | "apiconnectionerror"
        | "apitimeouterror"
        | "http_connection_failed"
        | "response_stream_connection_failed"
        | "response_stream_disconnected" => "network",
        "server_error"
        | "internal_server_error"
        | "internalservererror"
        | "overloaded"
        | "overloaded_error"
        | "flex_unavailable"
        | "policy_capacity_unavailable"
        | "server_overloaded" => "server",
        "invalid_request"
        | "invalid_request_error"
        | "badrequesterror"
        | "bad_request"
        | "invalid_prompt"
        | "model_not_found"
        | "context_window_exceeded"
        | "max_output_tokens"
        | "content_policy_violation"
        | "request_too_large"
        | "cyber_policy"
        | "bio_policy"
        | "misalignment_policy_violation"
        | "inference_hook_denied" => "request",
        _ => from_text(text),
    }
}

fn from_text(text: &str) -> &'static str {
    if let Some(status) = STATUS.captures(text)
        && let Some(category) = status[1].parse().ok().and_then(http)
    {
        return category;
    }
    static PATTERNS: LazyLock<[(&str, Regex); 5]> = LazyLock::new(|| {
        [
            ("limit", "rate limit|usage limit|too many requests|quota (exceeded|exhausted)|\
                exceeded your (current )?quota|insufficient (quota|credit)|credit balance|\
                billing error|限额|限流|额度不足|欠费"),
            ("auth", "unauthorized|forbidden|permission denied|authentication (error|failed)|\
                (invalid|incorrect) api key|invalid token|token expired|not authenticated|\
                登录失效|没有权限|无权访问"),
            ("network", "timed? out|timeout|network error|connection (failed|refused|reset|error|closed)|\
                stream disconnected|error sending request|fetch failed|unable to connect|socket hang up|\
                econnrefused|econnreset|enotfound|etimedout|超时|无法连接|连接断开"),
            ("server", "server error|internal error|overloaded|service unavailable|bad gateway|\
                服务器错误|服务端错误|过载"),
            ("request", "(bad|invalid) request|(request|prompt|input) (is )?too long|context length|\
                context window exceeded|model not found|model .{1,80} does not exist|content policy|\
                请求过长|内容太长|模型不存在"),
        ].map(|(kind, pattern)| (kind, Regex::new(pattern).unwrap()))
    });
    let text = text.to_ascii_lowercase().replace(['_', '-'], " ");
    PATTERNS
        .iter()
        .find(|(_, re)| re.is_match(&text))
        .map_or("unknown", |(kind, _)| kind)
}

pub(crate) fn detail(code: &Value, message: &Value) -> Value {
    summary(
        category(code, message.as_str().unwrap_or_default()),
        message,
    )
}

pub(crate) fn summary(category: &str, message: &Value) -> Value {
    let text = message.as_str().unwrap_or_default();
    let line = text
        .split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap();
    let clean = URL.replace_all(line, "$1$2");
    let clean = SECRET.replace_all(&clean, "$label[已隐去]");
    let mut chars = clean.chars();
    let message: String = chars.by_ref().take(200).collect();
    json!({"category":category, "message":(!message.is_empty()).then_some(message),
           "truncated":chars.next().is_some()})
}
