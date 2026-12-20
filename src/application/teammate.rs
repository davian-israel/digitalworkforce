//! Teammate port: turns facts about an employee's work into the words it says
//! in chat or on a call.
//!
//! The brain never decides *what happened*: tasks are run by the
//! `AgentExecutor` and recorded in the audit trail before the brain is asked to
//! talk about them. `ScriptedBrain` phrases those facts deterministically;
//! `ClaudeBrain` asks the Claude API to say the same facts naturally, and falls
//! back to the script if the API is unavailable.

use async_trait::async_trait;
use chrono::{Timelike, Utc};
use serde_json::json;

use crate::domain::collaboration::Intent;
use crate::domain::workforce::TaskStatus;

use super::TaskReport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    TeamChat,
    DirectMessage,
    Call,
}

impl Channel {
    pub fn label(&self) -> &'static str {
        match self {
            Channel::TeamChat => "the team group chat",
            Channel::DirectMessage => "a one-to-one chat",
            Channel::Call => "a voice call",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RecentWork {
    pub function_name: String,
    pub instruction: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct ReplyContext {
    pub business_name: String,
    pub employee_name: String,
    pub job_title: String,
    pub functions: Vec<(String, String)>, // (name, summary)
    pub teammates: Vec<String>,           // "Name (Title)"
    pub recent_work: Vec<RecentWork>,     // newest first
    pub history: Vec<(String, String)>,   // (speaker, text), oldest first
    pub message: String,
    pub intent: Intent,
    pub task: Option<TaskReport>,
    /// The request was work, but this employee couldn't take it.
    pub refusal: Option<String>,
    pub channel: Channel,
}

#[async_trait]
pub trait TeammateBrain: Send + Sync {
    fn name(&self) -> &'static str;
    async fn reply(&self, ctx: &ReplyContext) -> String;
}

// ---------------------------------------------------------------------

pub struct ScriptedBrain;

fn list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn greeting_word() -> &'static str {
    // UK business hours; good enough for a greeting.
    match Utc::now().hour() {
        0..=11 => "Morning",
        12..=16 => "Afternoon",
        _ => "Evening",
    }
}

impl ScriptedBrain {
    pub fn compose(ctx: &ReplyContext) -> String {
        let voice = ctx.channel == Channel::Call;
        let function_names: Vec<String> = ctx.functions.iter().map(|(n, _)| n.to_lowercase()).collect();

        if let Some(reason) = &ctx.refusal {
            return reason.clone();
        }
        if let Some(t) = &ctx.task {
            return match t.status {
                TaskStatus::Completed => {
                    let steps = list(&t.steps_done.iter().map(|s| lower_first(s)).collect::<Vec<_>>());
                    if voice {
                        format!("Done. I handled that as {}: {steps}. It's on my timesheet.", t.function_name.to_lowercase())
                    } else {
                        format!("Done ✅ I picked that up under {}: {steps}. Every step is on my timesheet if you want to check it.", t.function_name)
                    }
                }
                TaskStatus::Escalated => {
                    let awaiting = lower_first(&t.awaiting.clone().unwrap_or_else(|| "finish".into()));
                    let why = t.reason.clone().unwrap_or_default();
                    format!(
                        "I've got that ready, but I've stopped before the last step ({awaiting}). {why} Tell me how you'd like me to handle it and I'll finish it."
                    )
                }
            };
        }
        match &ctx.intent {
            Intent::Greeting => format!(
                "{}! {} here, your {}. Ready when you are for anything on {}.",
                greeting_word(),
                ctx.employee_name,
                ctx.job_title,
                list(&function_names)
            ),
            Intent::Capabilities => {
                let detail: Vec<String> = ctx.functions.iter().map(|(n, s)| format!("{n} ({})", s.trim_end_matches('.').to_lowercase())).collect();
                let how = if voice { "Just tell me what you need." } else { "Start a message with \"please\" or /task and I'll get going." };
                format!("I'm {}, your {}. I look after {}. {how}", ctx.employee_name, ctx.job_title, list(&detail))
            }
            Intent::StatusCheck => {
                if ctx.recent_work.is_empty() {
                    return format!("Nothing on my desk yet. I'm free for {}.", list(&function_names));
                }
                let done = ctx.recent_work.iter().filter(|w| w.status == "completed").count();
                let waiting: Vec<&RecentWork> = ctx.recent_work.iter().filter(|w| w.status == "escalated").collect();
                let latest = &ctx.recent_work[0];
                let mut out = format!(
                    "Update from me: {done} task{} done recently. Latest was \"{}\" ({}, {}).",
                    if done == 1 { "" } else { "s" },
                    latest.instruction.chars().take(80).collect::<String>(),
                    latest.function_name.to_lowercase(),
                    if latest.status == "escalated" { "waiting for your OK" } else { "done" }
                );
                if let Some(w) = waiting.first() {
                    out.push_str(&format!(
                        " {} waiting on your OK, including \"{}\".",
                        if waiting.len() == 1 { "One is".to_string() } else { format!("{} are", waiting.len()) },
                        w.instruction.chars().take(60).collect::<String>()
                    ));
                }
                out
            }
            Intent::AssignTask(_) | Intent::Chat => {
                let how = if voice { "say \"please\" and what you need" } else { "start with \"please\" or /task" };
                format!(
                    "Noted, thanks. If you'd like me to act on it, {how} and I'll run it as {}.",
                    function_names.first().cloned().unwrap_or_else(|| "part of my role".into())
                )
            }
        }
    }
}

#[async_trait]
impl TeammateBrain for ScriptedBrain {
    fn name(&self) -> &'static str {
        "scripted-v1"
    }
    async fn reply(&self, ctx: &ReplyContext) -> String {
        ScriptedBrain::compose(ctx)
    }
}

// ---------------------------------------------------------------------

/// Speaks through the Claude Messages API. Facts come from the domain; the
/// model only chooses the words, and must not claim work it wasn't told about.
pub struct ClaudeBrain {
    client: reqwest::Client,
    api_key: String,
    model: String,
}

impl ClaudeBrain {
    pub fn new(api_key: String, model: String) -> ClaudeBrain {
        let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().unwrap_or_default();
        ClaudeBrain { client, api_key, model }
    }

    fn system_prompt(ctx: &ReplyContext) -> String {
        let functions: Vec<String> = ctx.functions.iter().map(|(n, s)| format!("- {n}: {s}")).collect();
        let work: Vec<String> = ctx
            .recent_work
            .iter()
            .take(8)
            .map(|w| format!("- [{}] {}: {}", w.status, w.function_name, w.instruction))
            .collect();
        let task = match &ctx.task {
            Some(t) => format!(
                "You have JUST run this task and it is recorded in your audit trail:\n- instruction: {}\n- function: {}\n- result: {}\n- steps done: {}\n- stopped before: {}\n- reason: {}",
                t.instruction,
                t.function_name,
                t.status.as_str(),
                t.steps_done.join(", "),
                t.awaiting.clone().unwrap_or_else(|| "nothing".into()),
                t.reason.clone().unwrap_or_else(|| "n/a".into()),
            ),
            None => "You did not run any task for this message.".into(),
        };
        let refusal = ctx.refusal.as_ref().map(|r| format!("\nYou could NOT take this work on: {r}")).unwrap_or_default();
        format!(
            "You are {name}, the {title} at {biz}, a UK small business. You are an AI digital employee and you are open about that if asked. \
You are talking to your boss in {channel}. Other teammates: {mates}.\n\
Your business functions:\n{functions}\n\
Your recent work (newest first):\n{work}\n\
{task}{refusal}\n\n\
Rules: reply as a friendly, concise colleague in British English, at most 3 short sentences{voice}. \
Only mention work listed above; never invent tasks, numbers, customers or results. \
If they want you to do something new, tell them to start the message with \"please\" or /task so it is logged. \
If something is outside your functions, say which teammate or a human should handle it.",
            name = ctx.employee_name,
            title = ctx.job_title,
            biz = ctx.business_name,
            channel = ctx.channel.label(),
            mates = if ctx.teammates.is_empty() { "none".into() } else { ctx.teammates.join(", ") },
            functions = functions.join("\n"),
            work = if work.is_empty() { "- none yet".into() } else { work.join("\n") },
            voice = if ctx.channel == Channel::Call { ", spoken aloud, so no emoji, lists or markdown" } else { ", plain text, no markdown headings" },
        )
    }
}

#[async_trait]
impl TeammateBrain for ClaudeBrain {
    fn name(&self) -> &'static str {
        "claude"
    }

    async fn reply(&self, ctx: &ReplyContext) -> String {
        let mut messages: Vec<serde_json::Value> = Vec::new();
        let transcript: Vec<String> = ctx.history.iter().rev().take(12).rev().map(|(who, text)| format!("{who}: {text}")).collect();
        let user = if transcript.is_empty() {
            ctx.message.clone()
        } else {
            format!("Recent conversation:\n{}\n\nNew message to you: {}", transcript.join("\n"), ctx.message)
        };
        messages.push(json!({ "role": "user", "content": user }));
        let body = json!({
            "model": self.model,
            "max_tokens": 300,
            "system": Self::system_prompt(ctx),
            "messages": messages,
        });
        let result = self
            .client
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await;
        let text = match result {
            Ok(r) if r.status().is_success() => r.json::<serde_json::Value>().await.ok().and_then(|v| {
                v["content"].as_array().map(|blocks| {
                    blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("").trim().to_string()
                })
            }),
            Ok(r) => {
                tracing::warn!(status = %r.status(), "Claude API refused teammate reply; using script");
                None
            }
            Err(e) => {
                tracing::warn!(error = %e, "Claude API unreachable; using script");
                None
            }
        };
        match text {
            Some(t) if !t.is_empty() => t,
            _ => ScriptedBrain::compose(ctx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn ctx(intent: Intent) -> ReplyContext {
        ReplyContext {
            business_name: "Acme".into(),
            employee_name: "Sarah".into(),
            job_title: "Receptionist".into(),
            functions: vec![("Reception & call handling".into(), "Answer calls.".into())],
            teammates: vec![],
            recent_work: vec![],
            history: vec![],
            message: "hi".into(),
            intent,
            task: None,
            refusal: None,
            channel: Channel::TeamChat,
        }
    }

    #[test]
    fn scripted_replies_only_state_known_facts() {
        assert!(ScriptedBrain::compose(&ctx(Intent::StatusCheck)).contains("Nothing on my desk"));
        assert!(ScriptedBrain::compose(&ctx(Intent::Capabilities)).contains("I'm Sarah, your Receptionist"));

        let mut c = ctx(Intent::AssignTask("Refund Mr Smith".into()));
        c.task = Some(TaskReport {
            task_id: Uuid::new_v4(),
            function_name: "Reception & call handling".into(),
            instruction: "Refund Mr Smith".into(),
            status: TaskStatus::Escalated,
            steps_done: vec!["Answer in business name".into()],
            awaiting: Some("Log call".into()),
            reason: Some("Needs a human.".into()),
        });
        let r = ScriptedBrain::compose(&c);
        assert!(r.contains("stopped before the last step (log call)"));
    }
}
