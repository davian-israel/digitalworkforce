//! Catalogue bounded context: the modular products customers can hire.

use super::money::Money;
use super::ontology::Ontology;

/// A digital employee product (e.g. "Ledger — Finance Clerk").
#[derive(Debug, Clone)]
pub struct EmployeeOffering {
    pub code: String,
    pub iri: String,
    pub name: String,
    pub role: String,
    pub tagline: String,
    pub monthly_price: Money,
    pub max_functions: usize,
}

/// A business function an employee can be assigned to run.
#[derive(Debug, Clone)]
pub struct BusinessFunction {
    pub code: String,
    pub iri: String,
    pub name: String,
    pub summary: String,
    pub addon_price: Money,
    pub playbook: Vec<String>,
}

#[derive(Debug)]
pub struct Catalog {
    pub offerings: Vec<EmployeeOffering>,
    pub functions: Vec<BusinessFunction>,
    pub ontology: Ontology,
}

impl Catalog {
    pub fn offering(&self, code: &str) -> Option<&EmployeeOffering> {
        self.offerings.iter().find(|o| o.code == code)
    }

    pub fn function(&self, code: &str) -> Option<&BusinessFunction> {
        self.functions.iter().find(|f| f.code == code)
    }

    /// Functions this employee is qualified for, as inferred by the ontology.
    pub fn functions_for(&self, offering: &EmployeeOffering) -> Vec<&BusinessFunction> {
        self.functions
            .iter()
            .filter(|f| self.ontology.can_perform(&offering.iri, &f.iri))
            .collect()
    }
}
