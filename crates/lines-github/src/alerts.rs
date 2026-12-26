//! Open security alerts.

use fl_base::{Result, utf16};
use serde::Deserialize;

use crate::hub::Hub;
use crate::permissions::explain;
use crate::wake::fence;

/// The three kinds of security alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AlertKind {
    Dependabot,
    CodeScanning,
    SecretScanning,
}

impl AlertKind {
    const ALL: [Self; 3] = [Self::Dependabot, Self::CodeScanning, Self::SecretScanning];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dependabot => "dependabot",
            Self::CodeScanning => "code_scanning",
            Self::SecretScanning => "secret_scanning",
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            Self::Dependabot => "dependabot/alerts",
            Self::CodeScanning => "code-scanning/alerts",
            Self::SecretScanning => "secret-scanning/alerts",
        }
    }

    /// Why an alert may be closed, as GitHub words it for each kind.
    pub fn reasons(self) -> &'static [&'static str] {
        match self {
            Self::Dependabot => &[
                "fix_started",
                "inaccurate",
                "no_bandwidth",
                "not_used",
                "tolerable_risk",
            ],
            Self::CodeScanning => &["false positive", "won't fix", "used in tests"],
            Self::SecretScanning => &["false_positive", "wont_fix", "revoked", "used_in_tests"],
        }
    }
}

#[derive(Deserialize)]
struct Package {
    name: String,
    ecosystem: String,
}

#[derive(Deserialize)]
struct Dependency {
    package: Package,
    manifest_path: Option<String>,
    scope: Option<String>,
}

#[derive(Deserialize)]
struct Advisory {
    ghsa_id: String,
    summary: String,
    severity: String,
}

#[derive(Deserialize)]
struct Patched {
    identifier: String,
}

#[derive(Deserialize)]
struct Vulnerability {
    vulnerable_version_range: String,
    first_patched_version: Option<Patched>,
}

#[derive(Deserialize)]
struct Dependabot {
    number: i64,
    html_url: String,
    dependency: Dependency,
    security_advisory: Advisory,
    security_vulnerability: Vulnerability,
}

#[derive(Deserialize)]
struct Rule {
    description: Option<String>,
    severity: Option<String>,
    security_severity_level: Option<String>,
}

#[derive(Deserialize)]
struct Scanner {
    name: String,
}

#[derive(Deserialize)]
struct Said {
    text: String,
}

#[derive(Deserialize)]
struct Location {
    path: Option<String>,
    start_line: Option<i64>,
}

#[derive(Deserialize)]
struct Instance {
    message: Option<Said>,
    location: Option<Location>,
}

#[derive(Deserialize)]
struct Code {
    number: i64,
    html_url: String,
    rule: Rule,
    tool: Scanner,
    most_recent_instance: Instance,
}

/// The secret itself is not read, so it is dropped at the boundary.
#[derive(Deserialize)]
struct Secret {
    number: i64,
    html_url: String,
    secret_type: String,
    secret_type_display_name: Option<String>,
    validity: Option<String>,
    publicly_leaked: Option<bool>,
}

#[derive(Deserialize)]
struct Details {
    path: Option<String>,
    start_line: Option<i64>,
    commit_sha: Option<String>,
    issue_title_url: Option<String>,
    issue_comment_url: Option<String>,
    pull_request_comment_url: Option<String>,
}

#[derive(Deserialize)]
struct Found {
    #[serde(rename = "type")]
    kind: String,
    details: Details,
}

fn line(number: Option<i64>) -> String {
    number.map_or_else(|| "?".to_owned(), |n| n.to_string())
}

impl Hub {
    async fn alert_rows(&self, repo: &str, kind: AlertKind) -> Result<Vec<String>> {
        let path = format!("/repos/{repo}/{}?state=open&per_page=100", kind.path());
        Ok(match kind {
            AlertKind::Dependabot => self
                .list::<Dependabot>(repo, &path)
                .await?
                .iter()
                .map(|a| {
                    let fix = a.security_vulnerability.first_patched_version.as_ref();
                    let fix = fix.map_or_else(
                        || "no fixed version".to_owned(),
                        |f| format!("fixed in {}", f.identifier),
                    );
                    format!(
                        "- {}: {}, {} {} {} ({} scope, {}), {fix}. {}: {} {}",
                        a.number,
                        a.security_advisory.severity,
                        a.dependency.package.ecosystem,
                        a.dependency.package.name,
                        a.security_vulnerability.vulnerable_version_range,
                        a.dependency.scope.as_deref().unwrap_or("unknown"),
                        a.dependency
                            .manifest_path
                            .as_deref()
                            .unwrap_or("unknown manifest"),
                        a.security_advisory.ghsa_id,
                        a.security_advisory.summary,
                        a.html_url
                    )
                })
                .collect(),
            AlertKind::CodeScanning => self
                .list::<Code>(repo, &path)
                .await?
                .iter()
                .map(|a| {
                    let at = a.most_recent_instance.location.as_ref();
                    let said = a.most_recent_instance.message.as_ref();
                    format!(
                        "- {}: {}, {} at {}:{}. {} {} {}",
                        a.number,
                        a.rule
                            .security_severity_level
                            .as_deref()
                            .or(a.rule.severity.as_deref())
                            .unwrap_or("unrated"),
                        a.tool.name,
                        at.and_then(|at| at.path.as_deref()).unwrap_or("?"),
                        line(at.and_then(|at| at.start_line)),
                        a.rule.description.as_deref().unwrap_or_default(),
                        said.map_or("", |s| s.text.as_str()),
                        a.html_url
                    )
                })
                .collect(),
            AlertKind::SecretScanning => {
                let path = format!("{path}&hide_secret=true");
                let mut rows = Vec::new();
                for a in self.list::<Secret>(repo, &path).await? {
                    let path = format!(
                        "/repos/{repo}/secret-scanning/alerts/{}/locations?per_page=20",
                        a.number
                    );
                    let found: Vec<String> = self
                        .list::<Found>(repo, &path)
                        .await?
                        .into_iter()
                        .map(|Found { kind, details: d }| match &d.path {
                            Some(path) => format!(
                                "{path}:{} in {}",
                                line(d.start_line),
                                d.commit_sha.as_deref().map_or("?", |s| utf16::head(s, 10))
                            ),
                            None => d
                                .issue_title_url
                                .or(d.issue_comment_url)
                                .or(d.pull_request_comment_url)
                                .unwrap_or(kind),
                        })
                        .collect();
                    let found = match found.is_empty() {
                        true => "not reported".to_owned(),
                        false => found.join("; "),
                    };
                    let leaked = match a.publicly_leaked {
                        Some(true) => ", publicly leaked",
                        _ => "",
                    };
                    rows.push(format!(
                        "- {}: {}, validity {}{leaked}. Found: {found}. {}",
                        a.number,
                        a.secret_type_display_name.unwrap_or(a.secret_type),
                        a.validity.as_deref().unwrap_or("unknown"),
                        a.html_url
                    ));
                }
                rows
            }
        })
    }

    /// One kind that cannot be read does not hide the others.
    pub(crate) async fn alerts(&self, repo: &str, kind: Option<AlertKind>) -> Result<String> {
        let kinds = kind.map_or_else(|| AlertKind::ALL.to_vec(), |kind| vec![kind]);
        let mut sections = Vec::new();
        for kind in kinds {
            let body = match self.alert_rows(repo, kind).await {
                Ok(rows) if rows.is_empty() => "None open.".to_owned(),
                Ok(rows) => fence(&rows.join("\n")),
                Err(error) => explain(self, repo, error).message,
            };
            sections.push(format!("## {}\n{body}", kind.name()));
        }
        Ok(sections.join("\n\n"))
    }
}
