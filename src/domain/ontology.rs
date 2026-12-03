//! The Digital Workforce ontology.
//!
//! Four classes (`EmployeeOffering`, `BusinessFunction`, `Capability`,
//! `BusinessDomain`) and four object properties. The ontology is the single
//! source of truth for *who can do what*: an employee may be assigned a
//! business function only when its inferred capabilities cover everything the
//! function requires.
//!
//! Inference rule (expressed in OWL terms):
//!   `includesCapability` is transitive, and
//!   `hasCapability ∘ includesCapability ⊑ hasCapability`
//! so an employee that has a capability *bundle* has every capability inside it.
//!
//! Qualification rule:
//!   `canPerform(e, f) ⇔ requires(f) ⊆ closure(hasCapability(e))`

use std::collections::{BTreeSet, HashMap};

pub const NAMESPACE: &str = "https://digital-workforce.example/ontology#";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OntoClass {
    EmployeeOffering,
    BusinessFunction,
    Capability,
    BusinessDomain,
}

impl OntoClass {
    pub const ALL: [OntoClass; 4] = [
        OntoClass::EmployeeOffering,
        OntoClass::BusinessFunction,
        OntoClass::Capability,
        OntoClass::BusinessDomain,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            OntoClass::EmployeeOffering => "EmployeeOffering",
            OntoClass::BusinessFunction => "BusinessFunction",
            OntoClass::Capability => "Capability",
            OntoClass::BusinessDomain => "BusinessDomain",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            OntoClass::EmployeeOffering => "Digital employees",
            OntoClass::BusinessFunction => "Business functions",
            OntoClass::Capability => "Capabilities",
            OntoClass::BusinessDomain => "Business domains",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Predicate {
    HasCapability,
    RequiresCapability,
    IncludesCapability,
    InDomain,
}

impl Predicate {
    pub const ALL: [Predicate; 4] = [
        Predicate::HasCapability,
        Predicate::RequiresCapability,
        Predicate::IncludesCapability,
        Predicate::InDomain,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Predicate::HasCapability => "hasCapability",
            Predicate::RequiresCapability => "requiresCapability",
            Predicate::IncludesCapability => "includesCapability",
            Predicate::InDomain => "inDomain",
        }
    }

    /// rdfs:domain (allowed subject classes) and rdfs:range of the property.
    pub fn signature(&self) -> (&'static [OntoClass], OntoClass) {
        use OntoClass::*;
        match self {
            Predicate::HasCapability => (&[EmployeeOffering], Capability),
            Predicate::RequiresCapability => (&[BusinessFunction], Capability),
            Predicate::IncludesCapability => (&[Capability], Capability),
            Predicate::InDomain => (&[EmployeeOffering, BusinessFunction], BusinessDomain),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Concept {
    pub iri: String,
    pub class: OntoClass,
    pub label: String,
    pub comment: String,
}

#[derive(Debug, Clone)]
pub struct Triple {
    pub subject: String,
    pub predicate: Predicate,
    pub object: String,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum OntologyError {
    #[error("unknown concept {0}")]
    UnknownConcept(String),
    #[error("{subject} {predicate} {object} violates the domain/range of {predicate}")]
    SignatureViolation {
        subject: String,
        predicate: &'static str,
        object: String,
    },
    #[error("capability inclusion cycle through {0}")]
    Cycle(String),
}

#[derive(Debug)]
pub struct Ontology {
    concepts: HashMap<String, Concept>,
    triples: Vec<Triple>,
}

impl Ontology {
    /// Builds and validates the ontology: every triple must reference known
    /// concepts, respect its property's domain and range, and capability
    /// inclusion must be acyclic.
    pub fn new(concepts: Vec<Concept>, triples: Vec<Triple>) -> Result<Self, OntologyError> {
        let concepts: HashMap<String, Concept> =
            concepts.into_iter().map(|c| (c.iri.clone(), c)).collect();
        for t in &triples {
            let s = concepts
                .get(&t.subject)
                .ok_or_else(|| OntologyError::UnknownConcept(t.subject.clone()))?;
            let o = concepts
                .get(&t.object)
                .ok_or_else(|| OntologyError::UnknownConcept(t.object.clone()))?;
            let (domain, range) = t.predicate.signature();
            if !domain.contains(&s.class) || o.class != range {
                return Err(OntologyError::SignatureViolation {
                    subject: t.subject.clone(),
                    predicate: t.predicate.as_str(),
                    object: t.object.clone(),
                });
            }
        }
        let onto = Self { concepts, triples };
        onto.check_acyclic()?;
        Ok(onto)
    }

    fn objects<'a>(&'a self, subject: &'a str, p: Predicate) -> impl Iterator<Item = &'a str> + 'a {
        self.triples
            .iter()
            .filter(move |t| t.subject == subject && t.predicate == p)
            .map(|t| t.object.as_str())
    }

    fn check_acyclic(&self) -> Result<(), OntologyError> {
        let mut state: HashMap<&str, u8> = HashMap::new();
        for c in self.concepts.values().filter(|c| c.class == OntoClass::Capability) {
            self.visit(&c.iri, &mut state)?;
        }
        Ok(())
    }

    fn visit<'a>(&'a self, node: &'a str, state: &mut HashMap<&'a str, u8>) -> Result<(), OntologyError> {
        match state.get(node) {
            Some(1) => return Err(OntologyError::Cycle(node.to_string())),
            Some(2) => return Ok(()),
            _ => {}
        }
        state.insert(node, 1);
        for next in self.objects(node, Predicate::IncludesCapability) {
            self.visit(next, state)?;
        }
        state.insert(node, 2);
        Ok(())
    }

    /// Inferred capabilities: transitive closure over `includesCapability`.
    pub fn effective_capabilities(&self, offering: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut stack: Vec<&str> = self.objects(offering, Predicate::HasCapability).collect();
        while let Some(c) = stack.pop() {
            if out.insert(c.to_string()) {
                stack.extend(self.objects(c, Predicate::IncludesCapability));
            }
        }
        out
    }

    pub fn required_capabilities(&self, function: &str) -> BTreeSet<String> {
        self.objects(function, Predicate::RequiresCapability)
            .map(String::from)
            .collect()
    }

    pub fn missing_capabilities(&self, offering: &str, function: &str) -> Vec<String> {
        let have = self.effective_capabilities(offering);
        self.required_capabilities(function)
            .difference(&have)
            .cloned()
            .collect()
    }

    pub fn can_perform(&self, offering: &str, function: &str) -> bool {
        self.missing_capabilities(offering, function).is_empty()
    }

    pub fn label<'a>(&'a self, iri: &'a str) -> &'a str {
        self.concepts.get(iri).map(|c| c.label.as_str()).unwrap_or(iri)
    }

    pub fn concepts_of(&self, class: OntoClass) -> Vec<&Concept> {
        let mut v: Vec<&Concept> = self.concepts.values().filter(|c| c.class == class).collect();
        v.sort_by(|a, b| a.label.cmp(&b.label));
        v
    }

    pub fn triple_count(&self) -> usize {
        self.triples.len()
    }

    /// Serialises the ontology as OWL in Turtle syntax.
    pub fn to_turtle(&self) -> String {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let mut out = format!(
            "@prefix dw:   <{NAMESPACE}> .\n\
             @prefix owl:  <http://www.w3.org/2002/07/owl#> .\n\
             @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\n\
             <https://digital-workforce.example/ontology> a owl:Ontology ;\n    \
             rdfs:label \"Digital Workforce ontology\" ;\n    \
             rdfs:comment \"canPerform(e, f) holds when every capability f requiresCapability is in the closure of e hasCapability / includesCapability*.\" .\n\n"
        );
        for c in OntoClass::ALL {
            out.push_str(&format!("dw:{} a owl:Class ; rdfs:label \"{}\" .\n", c.as_str(), c.label()));
        }
        out.push('\n');
        for p in Predicate::ALL {
            let (domain, range) = p.signature();
            let domain = if domain.len() == 1 {
                format!("dw:{}", domain[0].as_str())
            } else {
                let members: Vec<String> = domain.iter().map(|d| format!("dw:{}", d.as_str())).collect();
                format!("[ a owl:Class ; owl:unionOf ( {} ) ]", members.join(" "))
            };
            let kind = if p == Predicate::IncludesCapability {
                "owl:ObjectProperty, owl:TransitiveProperty"
            } else {
                "owl:ObjectProperty"
            };
            out.push_str(&format!(
                "dw:{} a {kind} ;\n    rdfs:domain {domain} ;\n    rdfs:range dw:{} .\n",
                p.as_str(),
                range.as_str()
            ));
        }
        out.push_str("\ndw:hasCapability owl:propertyChainAxiom ( dw:hasCapability dw:includesCapability ) .\n\n");

        let mut concepts: Vec<&Concept> = self.concepts.values().collect();
        concepts.sort_by(|a, b| (a.class.as_str(), &a.iri).cmp(&(b.class.as_str(), &b.iri)));
        for c in concepts {
            out.push_str(&format!(
                "{} a dw:{} ;\n    rdfs:label \"{}\"",
                c.iri,
                c.class.as_str(),
                esc(&c.label)
            ));
            if !c.comment.is_empty() {
                out.push_str(&format!(" ;\n    rdfs:comment \"{}\"", esc(&c.comment)));
            }
            for p in Predicate::ALL {
                let objs: Vec<&str> = self.objects(&c.iri, p).collect();
                if !objs.is_empty() {
                    out.push_str(&format!(" ;\n    dw:{} {}", p.as_str(), objs.join(", ")));
                }
            }
            out.push_str(" .\n\n");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(iri: &str, class: OntoClass) -> Concept {
        Concept { iri: iri.into(), class, label: iri.into(), comment: String::new() }
    }
    fn t(s: &str, p: Predicate, o: &str) -> Triple {
        Triple { subject: s.into(), predicate: p, object: o.into() }
    }

    fn sample() -> Ontology {
        use OntoClass::*;
        use Predicate::*;
        Ontology::new(
            vec![
                c("dw:Ledger", EmployeeOffering),
                c("dw:Bookkeeping", BusinessFunction),
                c("dw:Scheduling", BusinessFunction),
                c("dw:FinancialRecords", Capability),
                c("dw:DoubleEntry", Capability),
                c("dw:BankRec", Capability),
                c("dw:Calendar", Capability),
            ],
            vec![
                t("dw:Ledger", HasCapability, "dw:FinancialRecords"),
                t("dw:FinancialRecords", IncludesCapability, "dw:DoubleEntry"),
                t("dw:FinancialRecords", IncludesCapability, "dw:BankRec"),
                t("dw:Bookkeeping", RequiresCapability, "dw:DoubleEntry"),
                t("dw:Bookkeeping", RequiresCapability, "dw:BankRec"),
                t("dw:Scheduling", RequiresCapability, "dw:Calendar"),
            ],
        )
        .unwrap()
    }

    #[test]
    fn infers_capabilities_from_bundles() {
        let o = sample();
        assert!(o.can_perform("dw:Ledger", "dw:Bookkeeping"));
        assert!(!o.can_perform("dw:Ledger", "dw:Scheduling"));
        assert_eq!(o.missing_capabilities("dw:Ledger", "dw:Scheduling"), vec!["dw:Calendar"]);
    }

    #[test]
    fn rejects_range_violations_and_cycles() {
        use OntoClass::*;
        use Predicate::*;
        let bad = Ontology::new(
            vec![c("dw:A", Capability), c("dw:F", BusinessFunction)],
            vec![t("dw:A", IncludesCapability, "dw:F")],
        );
        assert!(matches!(bad, Err(OntologyError::SignatureViolation { .. })));

        let cyclic = Ontology::new(
            vec![c("dw:A", Capability), c("dw:B", Capability)],
            vec![t("dw:A", IncludesCapability, "dw:B"), t("dw:B", IncludesCapability, "dw:A")],
        );
        assert!(matches!(cyclic, Err(OntologyError::Cycle(_))));
    }
}
