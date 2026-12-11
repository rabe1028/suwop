use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
enum Version {
    #[serde(rename = "2.0")]
    V2,
}

#[derive(Debug, Deserialize)]
pub(super) struct Message {
    #[serde(rename = "jsonrpc")]
    _version: Version,
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub(super) enum Id {
    Number(serde_json::Number),
    String(String),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum Body {
    Call {
        id: Option<Id>,
        method: Method,
        #[serde(default)]
        params: Value,
    },
    Error {
        id: Id,
        error: RpcError,
    },
    Result {
        id: Id,
        result: Value,
    },
}

#[derive(Debug, Deserialize)]
pub(super) enum Method {
    #[serde(rename = "session/request_permission")]
    Permission,
    #[serde(rename = "session/update")]
    Update,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub(super) struct RpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Deserialize)]
struct Permission {
    options: Vec<PermissionOption>,
}

#[derive(Deserialize)]
struct PermissionOption {
    #[serde(rename = "optionId")]
    id: String,
    kind: PermissionKind,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum PermissionKind {
    RejectOnce,
    RejectAlways,
    #[serde(other)]
    Other,
}

pub(super) fn answer(id: &Id, method: &Method, params: Value) -> Value {
    let error = |code, message: &str| json!({"jsonrpc":"2.0", "id":id, "error":{"code":code, "message":message}});
    if !matches!(method, Method::Permission) {
        return error(-32601, "Method not found");
    }
    let Ok(permission) = serde_json::from_value::<Permission>(params) else {
        return error(-32602, "Invalid permission options");
    };
    let rejected = [PermissionKind::RejectOnce, PermissionKind::RejectAlways]
        .into_iter()
        .find_map(|kind| permission.options.iter().find(|option| option.kind == kind));
    let outcome = rejected.map_or_else(
        || json!({"outcome":"cancelled"}),
        |option| json!({"outcome":"selected", "optionId":option.id}),
    );
    json!({"jsonrpc":"2.0", "id":id, "result":{"outcome":outcome}})
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct AgentCapabilities {
    pub prompt_capabilities: PromptCapabilities,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct PromptCapabilities {
    pub image: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Initialized {
    pub protocol_version: u64,
    #[serde(default)]
    pub agent_capabilities: AgentCapabilities,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Session {
    pub session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PromptResult {
    pub stop_reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Notification {
    pub session_id: String,
    pub update: Update,
}

#[derive(Deserialize)]
#[serde(tag = "sessionUpdate", rename_all = "snake_case")]
pub(super) enum Update {
    AgentMessageChunk {
        content: Content,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum Content {
    Text {
        text: String,
    },
    #[serde(other)]
    Other,
}
