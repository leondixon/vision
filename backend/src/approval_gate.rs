use crate::db::Database;
use crate::models::{ApprovalDecisionReq, ApprovalRequestRecord};
use crate::ws::{EventHub, ServerEvent};
use chrono::Utc;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, Mutex};
use uuid::Uuid;

const DEFAULT_APPROVAL_TIMEOUT_SECS: u64 = 300;

struct PendingApproval {
    record: ApprovalRequestRecord,
    tx: oneshot::Sender<ApprovalDecisionReq>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum ApprovalOutcome {
    Approved {
        record: ApprovalRequestRecord,
        edited: bool,
        payload: Value,
    },
    Rejected {
        record: ApprovalRequestRecord,
        reason: Option<String>,
    },
    TimedOut {
        record: ApprovalRequestRecord,
    },
}

#[derive(Clone)]
pub struct ApprovalGate {
    pending: Arc<Mutex<HashMap<String, PendingApproval>>>,
    timeout: Duration,
}

impl Default for ApprovalGate {
    fn default() -> Self {
        Self::new()
    }
}

impl ApprovalGate {
    pub fn new() -> Self {
        Self {
            pending: Arc::new(Mutex::new(HashMap::new())),
            timeout: Duration::from_secs(DEFAULT_APPROVAL_TIMEOUT_SECS),
        }
    }

    #[cfg(test)]
    pub fn with_timeout(timeout: Duration) -> Self {
        Self {
            pending: Arc::new(Mutex::new(HashMap::new())),
            timeout,
        }
    }

    pub async fn list_pending(&self) -> Vec<ApprovalRequestRecord> {
        let guard = self.pending.lock().await;
        let mut list: Vec<ApprovalRequestRecord> =
            guard.values().map(|p| p.record.clone()).collect();
        list.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        list
    }

    pub async fn resolve(
        &self,
        id: &str,
        decision: ApprovalDecisionReq,
    ) -> Result<ApprovalRequestRecord, String> {
        let norm = decision.decision.trim().to_ascii_lowercase();
        if norm != "approve" && norm != "reject" {
            return Err("decision must be 'approve' or 'reject'".to_string());
        }

        let pending = {
            let mut guard = self.pending.lock().await;
            guard.remove(id)
        };

        let Some(entry) = pending else {
            return Err(format!("No pending approval request found for id '{id}'"));
        };

        let mut updated = entry.record.clone();
        let now = Utc::now().to_rfc3339();
        if norm == "approve" {
            if let Some(ref edited) = decision.edited_payload {
                updated.payload = edited.clone();
            }
            updated.status = "approved".to_string();
        } else {
            updated.status = "rejected".to_string();
            updated.reason = decision.reason.clone();
        }
        updated.resolved_at = Some(now);

        let _ = entry.tx.send(ApprovalDecisionReq {
            decision: norm,
            edited_payload: decision.edited_payload,
            reason: decision.reason,
        });

        Ok(updated)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn request_approval(
        &self,
        db: &Database,
        events: &EventHub,
        chat_id: Option<String>,
        source: &str,
        action: &str,
        summary: String,
        payload: Value,
    ) -> Result<ApprovalOutcome, String> {
        let id = format!("appr-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let mut record = ApprovalRequestRecord {
            id: id.clone(),
            chat_id,
            source: source.to_string(),
            action: action.to_string(),
            summary,
            payload: payload.clone(),
            status: "pending".to_string(),
            reason: None,
            created_at: now,
            resolved_at: None,
        };

        let _ = db.upsert_approval_record(&record);

        let (tx, rx) = oneshot::channel::<ApprovalDecisionReq>();
        {
            let mut guard = self.pending.lock().await;
            guard.insert(
                id.clone(),
                PendingApproval {
                    record: record.clone(),
                    tx,
                },
            );
        }

        events.publish(ServerEvent::ApprovalRequested(record.clone()));

        match tokio::time::timeout(self.timeout, rx).await {
            Ok(Ok(decision)) => {
                let resolved_at = Utc::now().to_rfc3339();
                if decision.decision == "approve" {
                    let edited = decision.edited_payload.is_some();
                    let final_payload = decision.edited_payload.unwrap_or(payload);
                    record.payload = final_payload.clone();
                    record.status = "approved".to_string();
                    record.resolved_at = Some(resolved_at);
                    let _ = db.upsert_approval_record(&record);
                    events.publish(ServerEvent::ApprovalResolved(record.clone()));
                    Ok(ApprovalOutcome::Approved {
                        record,
                        edited,
                        payload: final_payload,
                    })
                } else {
                    record.status = "rejected".to_string();
                    record.reason = decision.reason.clone();
                    record.resolved_at = Some(resolved_at);
                    let _ = db.upsert_approval_record(&record);
                    events.publish(ServerEvent::ApprovalResolved(record.clone()));
                    Ok(ApprovalOutcome::Rejected {
                        record,
                        reason: decision.reason,
                    })
                }
            }
            Ok(Err(_)) => {
                self.pending.lock().await.remove(&id);
                record.status = "rejected".to_string();
                record.reason = Some("Approval channel closed".to_string());
                record.resolved_at = Some(Utc::now().to_rfc3339());
                let _ = db.upsert_approval_record(&record);
                events.publish(ServerEvent::ApprovalResolved(record.clone()));
                Ok(ApprovalOutcome::Rejected {
                    record,
                    reason: Some("Approval channel closed".to_string()),
                })
            }
            Err(_) => {
                self.pending.lock().await.remove(&id);
                record.status = "timed_out".to_string();
                record.reason = Some("Approval request timed out".to_string());
                record.resolved_at = Some(Utc::now().to_rfc3339());
                let _ = db.upsert_approval_record(&record);
                events.publish(ServerEvent::ApprovalResolved(record.clone()));
                Ok(ApprovalOutcome::TimedOut { record })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn test_approval_gate_approve_with_edit_and_reject() {
        let db = Database::open_in_memory().unwrap();
        let events = EventHub::new();
        let gate = ApprovalGate::with_timeout(Duration::from_secs(5));

        // 1. Approve with edited payload
        let gate_clone = gate.clone();
        let db_clone = db.clone();
        let events_clone = events.clone();
        let handle = tokio::spawn(async move {
            gate_clone
                .request_approval(
                    &db_clone,
                    &events_clone,
                    Some("chat-1".into()),
                    "slack",
                    "slack.post",
                    "Post to #engineering".into(),
                    json!({ "channel": "C01-ENG", "text": "original" }),
                )
                .await
                .unwrap()
        });

        tokio::time::sleep(Duration::from_millis(25)).await;
        let pending = gate.list_pending().await;
        assert_eq!(pending.len(), 1);
        let id = pending[0].id.clone();

        gate.resolve(
            &id,
            ApprovalDecisionReq {
                decision: "approve".into(),
                edited_payload: Some(json!({ "channel": "C01-ENG", "text": "edited by human" })),
                reason: None,
            },
        )
        .await
        .unwrap();

        match handle.await.unwrap() {
            ApprovalOutcome::Approved {
                edited, payload, ..
            } => {
                assert!(edited);
                assert_eq!(payload["text"], "edited by human");
            }
            other => panic!("expected Approved, got {other:?}"),
        }

        // 2. Reject
        let gate_clone = gate.clone();
        let db_clone = db.clone();
        let events_clone = events.clone();
        let handle2 = tokio::spawn(async move {
            gate_clone
                .request_approval(
                    &db_clone,
                    &events_clone,
                    Some("chat-1".into()),
                    "linear",
                    "linear.comment",
                    "Comment on ENG-101".into(),
                    json!({ "issue_id": "ENG-101", "body": "Ship it" }),
                )
                .await
                .unwrap()
        });

        tokio::time::sleep(Duration::from_millis(25)).await;
        let pending2 = gate.list_pending().await;
        assert_eq!(pending2.len(), 1);
        gate.resolve(
            &pending2[0].id,
            ApprovalDecisionReq {
                decision: "reject".into(),
                edited_payload: None,
                reason: Some("Not ready yet".into()),
            },
        )
        .await
        .unwrap();

        match handle2.await.unwrap() {
            ApprovalOutcome::Rejected { reason, .. } => {
                assert_eq!(reason.as_deref(), Some("Not ready yet"));
            }
            other => panic!("expected Rejected, got {other:?}"),
        }

        let history = db.list_approval_records(10).unwrap();
        assert_eq!(history.len(), 2);
    }
}
