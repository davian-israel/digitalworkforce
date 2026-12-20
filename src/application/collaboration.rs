//! Collaboration use cases: naming employees, team chat, direct messages and
//! calls. Work handed over in conversation runs through the same task use case
//! (and audit trail) as the workspace form.

use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use crate::domain::collaboration::{
    self as collab, best_function, classify, responders, strip_mentions, summarise_call, Author, Call, CallTurn, ChatMessage,
    ConversationKind, Intent, Member, MemberFunction,
};
use crate::domain::ordering::Customer;
use crate::domain::workforce::{Hire, HireStatus, Identity};
use crate::infrastructure::postgres as repo;

use super::teammate::{Channel, RecentWork, ReplyContext};
use super::{owned_hire, run_task_as, AppState, UseCaseError};

/// A hired employee together with how the collaboration context sees it.
#[derive(Debug, Clone)]
pub struct Teammate {
    pub hire: Hire,
    pub member: Member,
}

/// Every employee on the customer's team, in hiring order.
pub async fn roster(state: &AppState, customer: &Customer) -> Result<Vec<Teammate>, UseCaseError> {
    let hires = repo::hires_for_customer(&state.pool, customer.id).await?;
    Ok(hires
        .into_iter()
        .map(|h| {
            let role = state.catalog.offering(&h.offering_code).map(|o| o.role.clone()).unwrap_or_default();
            let functions = h
                .function_codes
                .iter()
                .filter_map(|c| state.catalog.function(c))
                .map(|f| MemberFunction { code: f.code.clone(), name: f.name.clone(), summary: f.summary.clone(), playbook: f.playbook.clone() })
                .collect();
            let member = Member {
                hire_id: h.id,
                name: h.display_name.clone(),
                title: h.title_or(&role).to_string(),
                active: h.status == HireStatus::Active,
                functions,
            };
            Teammate { hire: h, member }
        })
        .collect())
}

// ===================== Naming =====================

/// Use case: give an employee its own name and job title.
pub async fn rename_hire(state: &AppState, customer: &Customer, hire_id: Uuid, name: &str, job_title: &str) -> Result<(), UseCaseError> {
    let mut hire = owned_hire(state, customer, hire_id).await?;
    let team = repo::hires_for_customer(&state.pool, customer.id).await?;
    let before = (hire.display_name.clone(), hire.job_title.clone());
    hire.rename(Identity::new(name, job_title)?, &team)?;
    if (hire.display_name.clone(), hire.job_title.clone()) == before {
        return Ok(());
    }
    let mut tx = state.pool.begin().await?;
    repo::set_hire_identity(&mut tx, hire.id, &hire.display_name, hire.job_title.as_deref()).await?;
    repo::append_audit(
        &mut tx,
        hire.id,
        vec![(
            format!("customer:{}", customer.email),
            "employee.renamed".into(),
            json!({ "from": before.0, "to": hire.display_name, "job_title": hire.job_title.clone().unwrap_or_default() }),
        )],
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ===================== Chat =====================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thread {
    Team,
    Direct(Uuid),
}

pub struct ThreadView {
    pub team: Vec<Teammate>,
    pub messages: Vec<ChatMessage>,
}

async fn conversation_for(state: &AppState, customer: &Customer, thread: Thread) -> Result<Uuid, UseCaseError> {
    Ok(match thread {
        Thread::Team => repo::conversation_id(&state.pool, customer.id, ConversationKind::Team, None).await?,
        Thread::Direct(h) => {
            owned_hire(state, customer, h).await?;
            repo::conversation_id(&state.pool, customer.id, ConversationKind::Direct, Some(h)).await?
        }
    })
}

/// Use case: read a thread (the last 150 messages).
pub async fn thread(state: &AppState, customer: &Customer, thread: Thread) -> Result<ThreadView, UseCaseError> {
    let conversation_id = conversation_for(state, customer, thread).await?;
    let team = roster(state, customer).await?;
    let messages = repo::messages(&state.pool, conversation_id, 150).await?;
    Ok(ThreadView { team, messages })
}

fn speaker_name(author: &Author, team: &[Teammate]) -> String {
    match author {
        Author::Customer => "Boss".into(),
        Author::System => "System".into(),
        Author::Employee(id) => team.iter().find(|t| t.hire.id == *id).map(|t| t.member.name.clone()).unwrap_or_else(|| "Former employee".into()),
    }
}

/// Use case: the customer posts in a thread; the addressed teammates reply,
/// running any work they are handed as audited tasks.
pub async fn post_message(state: &AppState, customer: &Customer, thread: Thread, body: &str) -> Result<(), UseCaseError> {
    let conversation_id = conversation_for(state, customer, thread).await?;
    let team = roster(state, customer).await?;
    let message = ChatMessage::new(conversation_id, Author::Customer, body, None)?;
    repo::insert_message(&state.pool, &message).await?;

    let history: Vec<(String, String)> = repo::messages(&state.pool, conversation_id, 12)
        .await?
        .iter()
        .map(|m| (speaker_name(&m.author, &team), m.body.clone()))
        .collect();
    let members: Vec<Member> = team.iter().map(|t| t.member.clone()).collect();
    let direct = match thread {
        Thread::Direct(h) => Some(h),
        Thread::Team => None,
    };
    let channel = if direct.is_some() { Channel::DirectMessage } else { Channel::TeamChat };
    let request = strip_mentions(&message.body, &members);

    for hire_id in responders(&members, &message.body, direct) {
        let Some(mate) = team.iter().find(|t| t.hire.id == hire_id) else { continue };
        let reply = match speak(state, customer, mate, &team, &request, &history, channel).await? {
            Some((text, task_id)) => ChatMessage::new(conversation_id, Author::Employee(hire_id), &text, task_id)?,
            None => ChatMessage::new(
                conversation_id,
                Author::System,
                &format!("{} is suspended until your subscription is paid, so can't reply.", mate.member.name),
                None,
            )?,
        };
        repo::insert_message(&state.pool, &reply).await?;
    }
    Ok(())
}

/// One teammate answers one request. Returns None if the teammate is
/// suspended. Work requests are run as tasks before the reply is worded.
async fn speak(
    state: &AppState,
    customer: &Customer,
    mate: &Teammate,
    team: &[Teammate],
    request: &str,
    history: &[(String, String)],
    channel: Channel,
) -> Result<Option<(String, Option<Uuid>)>, UseCaseError> {
    if !mate.member.active {
        return Ok(None);
    }
    let intent = classify(request);
    let mut task = None;
    let mut refusal = None;

    if let Intent::AssignTask(instruction) = &intent {
        // "/task …" is an explicit order: run it under the closest function.
        let forced = request.trim_start().to_lowercase().starts_with("/task");
        let fits = mate.member.functions.iter().map(|f| collab::relevance(instruction, f)).max().unwrap_or(0);
        let better = collab::best_member(&team.iter().map(|t| t.member.clone()).collect::<Vec<_>>(), instruction)
            .filter(|m| m.hire_id != mate.hire.id)
            .map(|m| (m.name.clone(), m.title.clone()));
        match (fits, better) {
            (0, Some((name, title))) if !forced => {
                refusal = Some(format!(
                    "That one sounds like a job for {name}, our {title}. Mention @{name} and they'll pick it up. It isn't one of my functions."
                ));
            }
            (0, None) if !forced => {
                let mine: Vec<String> = mate.member.functions.iter().map(|f| f.name.to_lowercase()).collect();
                refusal = Some(format!(
                    "I'm not sure that's part of my job: I run {}. If it is, send it again starting with /task and I'll do it under my closest function. If not, nobody on the team covers it yet, so you could hire someone for it.",
                    mine.join(" and ")
                ));
            }
            _ => {
                if let Some(function) = best_function(&mate.member, instruction) {
                    let via = match channel {
                        Channel::TeamChat => "team-chat",
                        Channel::DirectMessage => "direct-message",
                        Channel::Call => "call",
                    };
                    match run_task_as(state, customer, &mate.hire, &function.code, instruction, via).await {
                        Ok(report) => task = Some(report),
                        Err(UseCaseError::Workforce(e)) => refusal = Some(e.to_string()),
                        Err(e) => return Err(e),
                    }
                }
            }
        }
    }

    let recent_work = repo::recent_tasks(&state.pool, mate.hire.id, 10)
        .await?
        .into_iter()
        .map(|(code, instruction, status)| RecentWork {
            function_name: state.catalog.function(&code).map(|f| f.name.clone()).unwrap_or(code),
            instruction,
            status,
        })
        .collect();
    let ctx = ReplyContext {
        business_name: customer.business_name.clone(),
        employee_name: mate.member.name.clone(),
        job_title: mate.member.title.clone(),
        functions: mate.member.functions.iter().map(|f| (f.name.clone(), f.summary.clone())).collect(),
        teammates: team.iter().filter(|t| t.hire.id != mate.hire.id).map(|t| format!("{} ({})", t.member.name, t.member.title)).collect(),
        recent_work,
        history: history.to_vec(),
        message: request.to_string(),
        intent,
        task: task.clone(),
        refusal,
        channel,
    };
    let text = state.brain.reply(&ctx).await;
    Ok(Some((text, task.map(|t| t.task_id))))
}

// ===================== Calls =====================

pub struct SpokenTurn {
    pub hire_id: Uuid,
    pub name: String,
    pub text: String,
}

pub struct CallView {
    pub call: Call,
    pub team: Vec<Teammate>,
    pub participants: Vec<Teammate>,
    pub turns: Vec<CallTurn>,
}

fn participants(team: &[Teammate], call_hire: Option<Uuid>) -> Vec<Teammate> {
    team.iter().filter(|t| call_hire.is_none_or(|h| h == t.hire.id)).cloned().collect()
}

async fn audit_call(state: &AppState, customer: &Customer, hire_ids: &[Uuid], action: &str, detail: serde_json::Value) -> Result<(), UseCaseError> {
    let mut tx = state.pool.begin().await?;
    for id in hire_ids {
        repo::append_audit(&mut tx, *id, vec![(format!("customer:{}", customer.email), action.into(), detail.clone())]).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Use case: ring one employee, or start a team huddle (hire_id = None).
/// Everyone on the call says hello (in a huddle, gives a stand-up update).
pub async fn start_call(state: &AppState, customer: &Customer, hire_id: Option<Uuid>) -> Result<Uuid, UseCaseError> {
    if let Some(h) = hire_id {
        owned_hire(state, customer, h).await?;
    }
    let team = roster(state, customer).await?;
    let on_call = participants(&team, hire_id);
    let members: Vec<Member> = on_call.iter().map(|t| t.member.clone()).collect();
    let call = Call::start(customer.id, hire_id, &members)?;
    repo::insert_call(&state.pool, &call).await?;
    let ids: Vec<Uuid> = on_call.iter().filter(|t| t.member.active).map(|t| t.hire.id).collect();
    audit_call(state, customer, &ids, "call.started", json!({ "call": call.id.to_string(), "kind": if call.is_huddle() { "huddle" } else { "one-to-one" } })).await?;

    let opener = if call.is_huddle() { "Quick stand-up: what's your update?" } else { "Hi" };
    for mate in on_call.iter().filter(|t| t.member.active) {
        if let Some((text, _)) = speak(state, customer, mate, &team, opener, &[], Channel::Call).await? {
            let turn = CallTurn { speaker: Author::Employee(mate.hire.id), text, spoken_at: Utc::now() };
            repo::insert_turn(&state.pool, call.id, &turn, None).await?;
        }
    }
    Ok(call.id)
}

async fn owned_call(state: &AppState, customer: &Customer, call_id: Uuid) -> Result<Call, UseCaseError> {
    match repo::find_call(&state.pool, call_id).await? {
        Some(c) if c.customer_id == customer.id => Ok(c),
        _ => Err(UseCaseError::NotFound),
    }
}

pub async fn call_view(state: &AppState, customer: &Customer, call_id: Uuid) -> Result<CallView, UseCaseError> {
    let call = owned_call(state, customer, call_id).await?;
    let team = roster(state, customer).await?;
    let participants = participants(&team, call.hire_id);
    let turns = repo::call_turns(&state.pool, call.id).await?;
    Ok(CallView { call, team, participants, turns })
}

/// Use case: the customer says something on a live call; whoever it's for answers.
pub async fn call_say(state: &AppState, customer: &Customer, call_id: Uuid, text: &str) -> Result<Vec<SpokenTurn>, UseCaseError> {
    let call = owned_call(state, customer, call_id).await?;
    call.ensure_live()?;
    let text = collab::clean_text(text)?;
    let team = roster(state, customer).await?;
    let on_call = participants(&team, call.hire_id);
    let members: Vec<Member> = on_call.iter().map(|t| t.member.clone()).collect();

    let history: Vec<(String, String)> = repo::call_turns(&state.pool, call.id)
        .await?
        .iter()
        .map(|t| (speaker_name(&t.speaker, &team), t.text.clone()))
        .collect();
    repo::insert_turn(&state.pool, call.id, &CallTurn { speaker: Author::Customer, text: text.clone(), spoken_at: Utc::now() }, None).await?;

    let request = strip_mentions(&text, &members);
    let mut said = Vec::new();
    for hire_id in responders(&members, &text, call.hire_id) {
        let Some(mate) = on_call.iter().find(|t| t.hire.id == hire_id) else { continue };
        if let Some((reply, task_id)) = speak(state, customer, mate, &team, &request, &history, Channel::Call).await? {
            let turn = CallTurn { speaker: Author::Employee(hire_id), text: reply.clone(), spoken_at: Utc::now() };
            repo::insert_turn(&state.pool, call.id, &turn, task_id).await?;
            said.push(SpokenTurn { hire_id, name: mate.member.name.clone(), text: reply });
        }
    }
    Ok(said)
}

/// Use case: hang up. The call summary is posted to the matching chat thread
/// and the call is recorded on each participant's audit trail.
pub async fn end_call(state: &AppState, customer: &Customer, call_id: Uuid) -> Result<(), UseCaseError> {
    let mut call = owned_call(state, customer, call_id).await?;
    if call.end(Utc::now()).is_err() {
        return Ok(()); // already ended: hanging up twice is harmless
    }
    let team = roster(state, customer).await?;
    let on_call = participants(&team, call.hire_id);
    let members: Vec<Member> = on_call.iter().map(|t| t.member.clone()).collect();
    let turns = repo::call_turns(&state.pool, call.id).await?;
    let tasks = repo::call_tasks(&state.pool, call.id).await?;
    let summary = summarise_call(&call, &turns, &members, &tasks);
    if !repo::end_call(&state.pool, &call, &summary).await? {
        return Ok(());
    }
    let thread = match call.hire_id {
        Some(h) => Thread::Direct(h),
        None => Thread::Team,
    };
    let conversation_id = conversation_for(state, customer, thread).await?;
    repo::insert_message(&state.pool, &ChatMessage::new(conversation_id, Author::System, &summary, None)?).await?;
    let ids: Vec<Uuid> = on_call.iter().map(|t| t.hire.id).collect();
    let duration = collab::format_duration(call.started_at, call.ended_at.unwrap_or_else(Utc::now));
    audit_call(state, customer, &ids, "call.ended", json!({ "call": call.id.to_string(), "duration": duration, "turns": turns.len(), "tasks": tasks })).await?;
    Ok(())
}
