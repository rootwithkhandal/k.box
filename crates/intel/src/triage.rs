//! Local deterministic email classification and VIP sender priority rules.

use crate::Report;
use crate::ioc::Severity;

/// Local triage categories (`upgrades.md` Part 3 #15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Security,
    Research,
    Projects,
    Finance,
    Personal,
    Administrative,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Security => "security",
            Self::Research => "research",
            Self::Projects => "projects",
            Self::Finance => "finance",
            Self::Personal => "personal",
            Self::Administrative => "administrative",
        }
    }
}

/// Priority level derived from VIP rules and security findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Normal,
    Elevated,
    Vip,
    UrgentSecurity,
}

/// Deterministic VIP matching rule (exact address or sender domain).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VipRule {
    /// Exact lowercase email (`alice@example.com`) or domain suffix (`@example.com`).
    pub pattern: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriageResult {
    pub category: Category,
    pub priority: Priority,
    pub matched_vip: Option<String>,
}

const SECURITY_TERMS: &[&str] = &[
    "security", "alert", "breach", "cve-", "vulnerability", "phish", "2fa", "mfa", "password",
    "sign-in", "login attempt", "unauthorized", "suspicious", "advisory",
];
const RESEARCH_TERMS: &[&str] = &[
    "arxiv", "paper", "preprint", "benchmark", "dataset", "research", "rfc ", "whitepaper",
    "conference", "cfp", "journal",
];
const PROJECT_TERMS: &[&str] = &[
    "pull request", "github", "commit", "release", "roadmap", "milestone", "sprint", "deploy",
    "build failed", "issue #", "merge",
];
const FINANCE_TERMS: &[&str] = &[
    "invoice", "receipt", "payment", "statement", "billing", "subscription", "refund", "tax",
    "wire transfer", "payroll",
];
const ADMIN_TERMS: &[&str] = &[
    "policy", "terms of service", "privacy policy", "account update", "verification", "compliance",
    "hr ", "onboarding", "contract", "agreement",
];

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

/// Classifies an offline [`Report`] using local keyword and risk heuristics.
pub fn classify(report: &Report, vip_rules: &[VipRule]) -> TriageResult {
    let from = report.from.trim().to_ascii_lowercase();
    let text = format!(
        "{}\n{}",
        report.subject.to_ascii_lowercase(),
        report.plain_body.to_ascii_lowercase()
    );

    let has_high_risk = report.findings.iter().any(|f| f.severity == Severity::High);
    let has_med_risk = report.findings.iter().any(|f| f.severity == Severity::Medium);

    let category = if has_high_risk || contains_any(&text, SECURITY_TERMS) {
        Category::Security
    } else if contains_any(&text, FINANCE_TERMS) {
        Category::Finance
    } else if contains_any(&text, RESEARCH_TERMS) {
        Category::Research
    } else if contains_any(&text, PROJECT_TERMS) {
        Category::Projects
    } else if contains_any(&text, ADMIN_TERMS) {
        Category::Administrative
    } else {
        Category::Personal
    };

    let matched_vip = vip_rules.iter().find_map(|rule| {
        let pat = rule.pattern.trim().to_ascii_lowercase();
        if pat.is_empty() {
            return None;
        }
        let hit = if pat.starts_with('@') {
            from.ends_with(&pat)
        } else {
            from == pat
        };
        hit.then(|| rule.label.clone())
    });

    let priority = if has_high_risk {
        Priority::UrgentSecurity
    } else if matched_vip.is_some() {
        Priority::Vip
    } else if has_med_risk || category == Category::Security {
        Priority::Elevated
    } else {
        Priority::Normal
    };

    TriageResult {
        category,
        priority,
        matched_vip,
    }
}
