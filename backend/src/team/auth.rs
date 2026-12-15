use crate::routes::AuthContext;
use axum::extract::Extension;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamPrincipal {
    Ui,
    Persona(String),
    Automation(String),
    Agent(String),
}

pub fn principal_from_auth(auth: Option<&AuthContext>) -> TeamPrincipal {
    match auth {
        None | Some(AuthContext::UiClient) => TeamPrincipal::Ui,
        Some(AuthContext::AgentSession(info)) => {
            if let Some(pid) = info.chat_id.strip_prefix("team-automation:") {
                TeamPrincipal::Automation(pid.to_string())
            } else if let Some(pid) = info.chat_id.strip_prefix("team:") {
                TeamPrincipal::Persona(pid.to_string())
            } else {
                TeamPrincipal::Agent(info.chat_id.clone())
            }
        }
    }
}

pub fn principal(ext: Option<Extension<AuthContext>>) -> TeamPrincipal {
    match ext {
        Some(Extension(ctx)) => principal_from_auth(Some(&ctx)),
        None => TeamPrincipal::Ui,
    }
}

impl TeamPrincipal {
    /// Automation and Persona callers may only post as their own pid.
    /// UI and regular Agent callers may post as any persona.
    pub fn can_post_as(&self, target_persona_id: &str) -> bool {
        match self {
            TeamPrincipal::Ui | TeamPrincipal::Agent(_) => true,
            TeamPrincipal::Persona(pid) | TeamPrincipal::Automation(pid) => {
                pid == target_persona_id
            }
        }
    }

    /// Automation tokens may only trigger their own pid.
    pub fn can_trigger(&self, target_persona_id: &str) -> bool {
        match self {
            TeamPrincipal::Automation(pid) => pid == target_persona_id,
            _ => true,
        }
    }

    /// A Persona caller cannot trigger itself (409).
    /// Automation callers (`team-automation:<pid>`) ARE allowed to trigger their own persona.
    pub fn is_self_trigger(&self, target_persona_id: &str) -> bool {
        matches!(self, TeamPrincipal::Persona(pid) if pid == target_persona_id)
    }

    /// True when the caller is the persona itself (`team:<pid>`), used to set `turn_posted`.
    pub fn is_same_persona(&self, target_persona_id: &str) -> bool {
        matches!(self, TeamPrincipal::Persona(pid) if pid == target_persona_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp_manager::SessionTokenInfo;

    fn session_ctx(chat_id: &str, agent_id: &str) -> AuthContext {
        AuthContext::AgentSession(SessionTokenInfo {
            token: "clks_test".into(),
            chat_id: chat_id.into(),
            agent_id: agent_id.into(),
            workspace_dir: "/tmp".into(),
            created_at: "2026-12-15T00:00:00Z".into(),
        })
    }

    #[test]
    fn test_principal_parsing_and_permissions() {
        assert_eq!(principal(None), TeamPrincipal::Ui);
        assert_eq!(
            principal(Some(Extension(AuthContext::UiClient))),
            TeamPrincipal::Ui
        );

        let p = principal(Some(Extension(session_ctx("team:pm", "claude"))));
        assert_eq!(p, TeamPrincipal::Persona("pm".into()));
        assert!(p.can_post_as("pm"));
        assert!(!p.can_post_as("eng"));
        assert!(p.is_self_trigger("pm"));
        assert!(!p.is_self_trigger("eng"));
        assert!(p.is_same_persona("pm"));
        assert!(!p.is_same_persona("eng"));

        let auto = principal(Some(Extension(session_ctx(
            "team-automation:pm",
            "team-automation",
        ))));
        assert_eq!(auto, TeamPrincipal::Automation("pm".into()));
        assert!(auto.can_post_as("pm"));
        assert!(!auto.can_post_as("eng"));
        assert!(auto.can_trigger("pm"));
        assert!(!auto.can_trigger("eng"));
        assert!(!auto.is_self_trigger("pm"));
        assert!(!auto.is_same_persona("pm"));

        let agent = principal(Some(Extension(session_ctx("chat-123", "agy"))));
        assert_eq!(agent, TeamPrincipal::Agent("chat-123".into()));
        assert!(agent.can_post_as("pm"));
        assert!(agent.can_post_as("eng"));
        assert!(!agent.is_self_trigger("pm"));
        assert!(!agent.is_same_persona("pm"));
    }
}
