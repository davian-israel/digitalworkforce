//! Agent runtime port. The domain never talks to an LLM directly: it asks an
//! `AgentExecutor` to carry out a task and records every action it reports.
//!
//! `PlaybookExecutor` is a deterministic executor that walks the business
//! function's playbook from the ontology and escalates risky instructions to a
//! human. Swap in an LLM-backed executor (Claude, etc.) by implementing the
//! same trait; the audit trail and domain rules stay unchanged.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::domain::workforce::TaskStatus;

#[derive(Debug, Clone)]
pub struct AgentContext {
    pub employee_name: String,
    pub employee_role: String,
    pub function_name: String,
    pub playbook: Vec<String>,
    pub instruction: String,
}

#[derive(Debug, Clone)]
pub struct AgentAction {
    pub action: String,
    pub detail: Value,
}

#[derive(Debug, Clone)]
pub struct AgentOutcome {
    pub actions: Vec<AgentAction>,
    pub status: TaskStatus,
}

#[async_trait]
pub trait AgentExecutor: Send + Sync {
    fn name(&self) -> &'static str;
    async fn execute(&self, ctx: AgentContext) -> anyhow::Result<AgentOutcome>;
}

/// Words that always need a human's approval before the final step.
const ESCALATION_TERMS: &[&str] = &[
    "refund", "legal", "lawyer", "solicitor", "tribunal", "ombudsman", "safeguarding",
    "write off", "write-off", "delete", "urgent", "injury", "police",
];

pub struct PlaybookExecutor;

#[async_trait]
impl AgentExecutor for PlaybookExecutor {
    fn name(&self) -> &'static str {
        "playbook-v1"
    }

    async fn execute(&self, ctx: AgentContext) -> anyhow::Result<AgentOutcome> {
        let lower = ctx.instruction.to_lowercase();
        let trigger = ESCALATION_TERMS.iter().find(|t| lower.contains(*t));
        let mut actions = vec![AgentAction {
            action: "agent.plan".into(),
            detail: json!({
                "function": ctx.function_name,
                "steps": ctx.playbook.len(),
                "plan": ctx.playbook.join(" → "),
                "executor": self.name(),
            }),
        }];

        let last = ctx.playbook.len().saturating_sub(1);
        for (i, step) in ctx.playbook.iter().enumerate() {
            if trigger.is_some() && i == last {
                break; // never take the final, committing step without a human
            }
            actions.push(AgentAction {
                action: "agent.step".into(),
                detail: json!({ "step": i + 1, "name": step, "result": "done" }),
            });
        }

        let status = if let Some(term) = trigger {
            actions.push(AgentAction {
                action: "agent.escalated".into(),
                detail: json!({
                    "reason": format!("Instruction mentions \"{term}\": a human must approve before the final step."),
                    "awaiting": ctx.playbook.last().cloned().unwrap_or_default(),
                }),
            });
            TaskStatus::Escalated
        } else {
            let short: String = ctx.instruction.chars().take(140).collect();
            actions.push(AgentAction {
                action: "task.completed".into(),
                detail: json!({
                    "summary": format!("{} ({}) finished {}: {short}", ctx.employee_name, ctx.employee_role, ctx.function_name),
                }),
            });
            TaskStatus::Completed
        };
        Ok(AgentOutcome { actions, status })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(instruction: &str) -> AgentContext {
        AgentContext {
            employee_name: "Echo #1".into(),
            employee_role: "Customer Service Rep".into(),
            function_name: "Customer service".into(),
            playbook: vec!["Classify".into(), "Draft".into(), "Send".into()],
            instruction: instruction.into(),
        }
    }

    #[tokio::test]
    async fn completes_routine_work_and_escalates_risky_work() {
        let ok = PlaybookExecutor.execute(ctx("Reply to the opening-hours question")).await.unwrap();
        assert_eq!(ok.status, TaskStatus::Completed);
        assert_eq!(ok.actions.len(), 5);

        let risky = PlaybookExecutor.execute(ctx("Customer wants a refund for March")).await.unwrap();
        assert_eq!(risky.status, TaskStatus::Escalated);
        assert!(risky.actions.iter().all(|a| a.detail.get("name") != Some(&json!("Send"))));
    }
}
