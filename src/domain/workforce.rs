//! Workforce bounded context: hired digital employees and the tasks they run.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::ordering::OrderStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HireStatus {
    Active,
    Suspended,
}

impl HireStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            HireStatus::Active => "active",
            HireStatus::Suspended => "suspended",
        }
    }
    pub fn parse(s: &str) -> Self {
        if s == "active" { HireStatus::Active } else { HireStatus::Suspended }
    }
    /// An employee works only while its order is paid up.
    pub fn for_order(status: OrderStatus) -> Self {
        if status.allows_work() { HireStatus::Active } else { HireStatus::Suspended }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Completed,
    Escalated,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Completed => "completed",
            TaskStatus::Escalated => "escalated",
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum WorkforceError {
    #[error("This employee isn't assigned to that business function.")]
    FunctionNotAssigned,
    #[error("This employee is suspended until the subscription is paid.")]
    Inactive,
    #[error("Describe the task (at least a few words).")]
    EmptyInstruction,
    #[error("Give your employee a name of 1 to 40 characters, without @.")]
    InvalidName,
    #[error("Job titles can be up to 60 characters.")]
    InvalidTitle,
    #[error("Someone on your team already has that name. Pick another so @mentions stay clear.")]
    NameTaken,
}

/// A hired digital employee: one instance of an offering working for a customer.
#[derive(Debug, Clone)]
pub struct Hire {
    pub id: Uuid,
    pub customer_id: Uuid,
    pub offering_code: String,
    pub display_name: String,
    /// Customer-chosen job title; falls back to the offering's role.
    pub job_title: Option<String>,
    pub function_codes: Vec<String>,
    pub status: HireStatus,
    pub hired_at: DateTime<Utc>,
}

/// A validated new identity for an employee: its own name and job title.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub name: String,
    pub job_title: Option<String>,
}

impl Identity {
    pub fn new(name: &str, job_title: &str) -> Result<Identity, WorkforceError> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name.chars().count() > 40 || name.contains('@') || name.contains('<') {
            return Err(WorkforceError::InvalidName);
        }
        let title = job_title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.chars().count() > 60 || title.contains('<') {
            return Err(WorkforceError::InvalidTitle);
        }
        Ok(Identity { name, job_title: (!title.is_empty()).then_some(title) })
    }
}

#[derive(Debug, Clone)]
pub struct Task {
    pub id: Uuid,
    pub hire_id: Uuid,
    pub function_code: String,
    pub instruction: String,
}

impl Hire {
    /// Created only when the order that hires it has been paid for.
    pub fn new(customer_id: Uuid, offering_code: &str, employee_name: &str, function_codes: Vec<String>, ordinal: usize) -> Hire {
        Hire {
            id: Uuid::new_v4(),
            customer_id,
            offering_code: offering_code.to_string(),
            display_name: if ordinal <= 1 { employee_name.to_string() } else { format!("{employee_name} {ordinal}") },
            job_title: None,
            function_codes,
            status: HireStatus::Active,
            hired_at: Utc::now(),
        }
    }

    /// The job title shown to the team: the customer's own, or the product role.
    pub fn title_or<'a>(&'a self, role: &'a str) -> &'a str {
        self.job_title.as_deref().unwrap_or(role)
    }

    /// Rename the employee. Names must be unique within the customer's team
    /// (case-insensitive) so @mentions in team chat are unambiguous.
    pub fn rename(&mut self, identity: Identity, teammates: &[Hire]) -> Result<(), WorkforceError> {
        let taken = teammates
            .iter()
            .any(|t| t.id != self.id && t.display_name.to_lowercase() == identity.name.to_lowercase());
        if taken {
            return Err(WorkforceError::NameTaken);
        }
        self.display_name = identity.name;
        self.job_title = identity.job_title;
        Ok(())
    }

    /// An employee only takes work for the functions it was hired to run.
    pub fn assign_task(&self, function_code: &str, instruction: &str) -> Result<Task, WorkforceError> {
        if self.status != HireStatus::Active {
            return Err(WorkforceError::Inactive);
        }
        if !self.function_codes.iter().any(|f| f == function_code) {
            return Err(WorkforceError::FunctionNotAssigned);
        }
        let instruction = instruction.trim();
        if instruction.len() < 5 {
            return Err(WorkforceError::EmptyInstruction);
        }
        Ok(Task {
            id: Uuid::new_v4(),
            hire_id: self.id,
            function_code: function_code.to_string(),
            instruction: instruction.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspended_employees_refuse_work() {
        let mut h = Hire::new(Uuid::new_v4(), "ledger", "Ledger", vec!["bookkeeping".into()], 1);
        assert!(h.assign_task("bookkeeping", "Reconcile November").is_ok());
        assert_eq!(h.assign_task("rota", "Plan next week").unwrap_err(), WorkforceError::FunctionNotAssigned);
        h.status = HireStatus::for_order(OrderStatus::PastDue);
        assert_eq!(h.assign_task("bookkeeping", "Reconcile November").unwrap_err(), WorkforceError::Inactive);
    }

    #[test]
    fn employees_get_their_own_unique_names_and_titles() {
        let mut a = Hire::new(Uuid::new_v4(), "nova", "Nova", vec!["social_media".into()], 1);
        let b = Hire::new(a.customer_id, "ledger", "Ledger", vec!["bookkeeping".into()], 1);
        assert_eq!(a.display_name, "Nova");
        assert_eq!(Hire::new(a.customer_id, "nova", "Nova", vec![], 2).display_name, "Nova 2");

        a.rename(Identity::new("  Sarah   Jones ", "Head of Marketing").unwrap(), &[b.clone()]).unwrap();
        assert_eq!(a.display_name, "Sarah Jones");
        assert_eq!(a.title_or("Marketing Manager"), "Head of Marketing");

        assert_eq!(a.rename(Identity::new("ledger", "").unwrap(), &[b]).unwrap_err(), WorkforceError::NameTaken);
        assert_eq!(Identity::new("@bob", "").unwrap_err(), WorkforceError::InvalidName);
        assert_eq!(Identity::new("", "").unwrap_err(), WorkforceError::InvalidName);
    }
}
