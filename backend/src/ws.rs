use crate::models::{
    ActiveStreamSnapshot, AntigravityUsageResponse, ApprovalDecisionReq, ApprovalRequestRecord,
    BrowserScreenshot, Chat, ChatMessage, ContextWindowUsage, GitDiffResponse,
    PermissionDecisionReq, PermissionRequestEvent, PlanEntry, ToolCallRecord, UiCommandReq,
};
use crate::routes::AppState;
use crate::skills::SkillInfo;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "payload")]
pub enum ServerEvent {
    #[serde(rename = "chat:user_message")]
    ChatUserMessage(ChatMessage),
    #[serde(rename = "chat:updated")]
    ChatUpdated(Chat),
    #[serde(rename = "chat:stream_snapshot")]
    ChatStreamSnapshot(ActiveStreamSnapshot),
    #[serde(rename = "chat:delta")]
    ChatDelta { chat_id: String, text: String },
    #[serde(rename = "chat:thought")]
    ChatThought { chat_id: String, text: String },
    #[serde(rename = "chat:tool_call")]
    ChatToolCall {
        chat_id: String,
        tool_call: ToolCallRecord,
    },
    #[serde(rename = "chat:plan")]
    ChatPlan {
        chat_id: String,
        entries: Vec<PlanEntry>,
    },
    #[serde(rename = "chat:usage")]
    ChatUsage {
        chat_id: String,
        usage: ContextWindowUsage,
    },
    #[serde(rename = "chat:diff")]
    ChatDiff {
        chat_id: String,
        diff: GitDiffResponse,
    },
    #[serde(rename = "chat:done")]
    ChatDone {
        chat_id: String,
        message: Option<ChatMessage>,
    },
    #[serde(rename = "chat:error")]
    ChatError { chat_id: String, error: String },
    #[serde(rename = "permission:requested")]
    PermissionRequested(PermissionRequestEvent),
    #[serde(rename = "permission:resolved")]
    PermissionResolved {
        id: String,
        chat_id: String,
        outcome: String,
        option_id: Option<String>,
    },
    #[serde(rename = "approval:requested")]
    ApprovalRequested(ApprovalRequestRecord),
    #[serde(rename = "approval:resolved")]
    ApprovalResolved(ApprovalRequestRecord),
    #[serde(rename = "browser:screenshot")]
    BrowserScreenshot(BrowserScreenshot),
    #[serde(rename = "skills:updated")]
    SkillsUpdated {
        agent_id: String,
        workspace_dir: String,
        skills: Vec<SkillInfo>,
    },
    #[serde(rename = "swarm:event")]
    SwarmEvent {
        swarm_id: String,
        event: crate::swarm::types::SwarmEvent,
    },
    #[serde(rename = "team:event")]
    Team(crate::team::models::TeamWsEvent),
    #[serde(rename = "usage:claude_updated")]
    ClaudeUsageUpdated(AntigravityUsageResponse),
    #[serde(rename = "terminal:output")]
    TerminalOutput { id: String, data_b64: String },
    #[serde(rename = "terminal:exit")]
    TerminalExit {
        id: String,
        exit_code: Option<i32>,
    },
    #[serde(rename = "grok_bot:request")]
    GrokBotRequest(crate::grok_bot::GrokBotRequestRecord),
    #[serde(rename = "work:updated")]
    WorkUpdated { work_item_id: Option<String> },
    #[serde(rename = "ui_command")]
    UiCommand(UiCommandReq),
}

impl ServerEvent {
    /// Serializes the event to WebSocket JSON.
    /// Team events serialize as flat top-level `{ "type": "team_*", ... }` frames,
    /// UI commands serialize as `{ "type": "ui_command", "command": ... }`,
    /// while existing events keep `{ "type", "payload" }`.
    pub fn to_ws_json(&self) -> Result<String, serde_json::Error> {
        match self {
            ServerEvent::Team(ev) => serde_json::to_string(ev),
            ServerEvent::UiCommand(command) => serde_json::to_string(&json!({
                "type": "ui_command",
                "command": command,
            })),
            other => serde_json::to_string(other),
        }
    }
}

#[derive(Clone)]
pub struct EventHub {
    tx: broadcast::Sender<ServerEvent>,
}

impl EventHub {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self { tx }
    }

    pub fn publish(&self, event: ServerEvent) {
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.tx.subscribe()
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", content = "payload")]
enum ClientWsMessage {
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "permission:respond")]
    PermissionRespond {
        id: String,
        #[serde(flatten)]
        decision: PermissionDecisionReq,
    },
    #[serde(rename = "approval:respond")]
    ApprovalRespond {
        id: String,
        #[serde(flatten)]
        decision: ApprovalDecisionReq,
    },
    #[serde(rename = "swarm:post")]
    SwarmPost {
        swarm_id: String,
        #[serde(default = "default_swarm_author")]
        author: String,
        text: String,
        channel: Option<String>,
    },
    #[serde(rename = "terminal:input")]
    TerminalInput { id: String, data: String },
    #[serde(rename = "terminal:resize")]
    TerminalResize { id: String, cols: u16, rows: u16 },
}

fn default_swarm_author() -> String {
    "coordinator".to_string()
}

pub async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();

    // Linearize snapshot + broadcast subscription under active_streams lock so reconnecting
    // clients never miss or duplicate events between the snapshot and live stream.
    let (mut rx, active_snapshots) = {
        let map = state.active_streams.lock().await;
        let rx = state.events.subscribe();
        let snapshots: Vec<ActiveStreamSnapshot> = map
            .values()
            .map(|entry| entry.snapshot.clone())
            .collect();
        (rx, snapshots)
    };

    // Send initial active streams, pending permissions & approvals snapshots on connect
    for snap in active_snapshots {
        if let Ok(txt) = serde_json::to_string(&ServerEvent::ChatStreamSnapshot(snap)) {
            if sender.send(Message::Text(txt.into())).await.is_err() {
                return;
            }
        }
    }
    let pending_perms = state.acp_manager.list_pending_permissions().await;
    for perm in pending_perms {
        if let Ok(txt) = serde_json::to_string(&ServerEvent::PermissionRequested(perm)) {
            if sender.send(Message::Text(txt.into())).await.is_err() {
                return;
            }
        }
    }
    let pending_approvals = state.approval_gate.list_pending().await;
    for appr in pending_approvals {
        if let Ok(txt) = serde_json::to_string(&ServerEvent::ApprovalRequested(appr)) {
            if sender.send(Message::Text(txt.into())).await.is_err() {
                return;
            }
        }
    }

    let send_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(txt) = ev.to_ws_json() {
                        if sender.send(Message::Text(txt.into())).await.is_err() {
                            break;
                        }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Text(text) => {
                if let Ok(parsed) = serde_json::from_str::<ClientWsMessage>(&text) {
                    match parsed {
                        ClientWsMessage::Ping => {
                            let _ = json!({ "type": "pong" });
                        }
                        ClientWsMessage::PermissionRespond { id, decision } => {
                            let _ = state.acp_manager.resolve_permission(&id, decision).await;
                        }
                        ClientWsMessage::ApprovalRespond { id, decision } => {
                            let _ = state.approval_gate.resolve(&id, decision).await;
                        }
                        ClientWsMessage::SwarmPost {
                            swarm_id,
                            author,
                            text,
                            channel,
                        } => {
                            if let Some(inst) = state.swarms.get(&swarm_id) {
                                let _ = inst.post_message(&author, channel.as_deref(), &text);
                            }
                        }
                        ClientWsMessage::TerminalInput { id, data } => {
                            let _ = state.terminals.write_input(&id, data.as_bytes()).await;
                        }
                        ClientWsMessage::TerminalResize { id, cols, rows } => {
                            let _ = state.terminals.resize(&id, cols, rows).await;
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    send_task.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_command_serializes_flat_wire_frame() {
        let cmd = UiCommandReq {
            action: "open".into(),
            target: Some("chat".into()),
            id: Some("chat-123".into()),
            drawer: Some("diff".into()),
            split_chat_id: None,
            message: None,
            tone: None,
        };
        let raw = ServerEvent::UiCommand(cmd).to_ws_json().unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["type"], "ui_command");
        assert_eq!(parsed["command"]["action"], "open");
        assert_eq!(parsed["command"]["target"], "chat");
        assert_eq!(parsed["command"]["id"], "chat-123");
        assert_eq!(parsed["command"]["drawer"], "diff");
        assert!(parsed.get("payload").is_none());
    }
}
