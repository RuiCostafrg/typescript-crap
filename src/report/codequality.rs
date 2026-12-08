//! GitLab Code Quality JSON (a subset of the Code Climate issue format): one
//! issue per SARIF result that has a location. The completeness gate has no
//! file to anchor to, so it stays in the exit status and the other formats.
use crate::{FunctionMutation, FunctionScore, Report};
use serde::{Serialize, Serializer, ser::SerializeSeq};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;

#[derive(Serialize)]
struct Issue<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    check_name: &'static str,
    description: String,
    categories: [&'static str; 1],
    severity: &'static str,
    fingerprint: String,
    location: Location<'a>,
}
#[derive(Serialize)]
struct Location<'a> {
    path: &'a str,
    lines: Lines,
}
#[derive(Serialize)]
struct Lines {
    begin: usize,
    end: usize,
}

/// Fingerprints follow the function's identity rather than its line, so a
/// moved function keeps its issue across merge request comparisons. Repeats of
/// the same key in one report get an ordinal so each issue stays unique.
#[derive(Default)]
struct Fingerprints(HashMap<String, usize>);
impl Fingerprints {
    fn next(&mut self, rule: &str, path: &str, identity: &str) -> String {
        let key = format!("{rule}\0{path}\0{identity}");
        let ordinal = self.0.entry(key.clone()).or_default();
        let mut digest = Sha256::new();
        digest.update(key.as_bytes());
        if *ordinal > 0 {
            digest.update(format!("\0{ordinal}").as_bytes());
        }
        *ordinal += 1;
        hex::encode(digest.finalize())
    }
}

struct Issues<'a>(&'a Report);
impl Serialize for Issues<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let report = self.0;
        let mut fingerprints = Fingerprints::default();
        let mut sequence = serializer.serialize_seq(None)?;
        let mutation = report.mutation.as_ref().map(|m| &m.functions);
        for (index, f) in report.functions.iter().enumerate() {
            if f.failed {
                let evidence = mutation.map(|m| &m[index]).filter(|m| m.failed);
                sequence.serialize_element(&function_issue(
                    f,
                    report.threshold,
                    evidence,
                    &mut fingerprints,
                ))?;
            }
        }
        for e in &report.syntax_errors {
            sequence.serialize_element(&Issue {
                kind: "issue",
                check_name: "TSCRAP002",
                description: format!("Not scored: {}", e.message),
                categories: ["Bug Risk"],
                severity: "critical",
                fingerprint: fingerprints.next("TSCRAP002", &e.path, ""),
                location: Location {
                    path: &e.path,
                    lines: Lines {
                        begin: e.line,
                        end: e.line,
                    },
                },
            })?;
        }
        sequence.end()
    }
}

fn function_issue<'a>(
    f: &'a FunctionScore,
    threshold: f64,
    mutation: Option<&FunctionMutation>,
    fingerprints: &mut Fingerprints,
) -> Issue<'a> {
    let (check_name, category, description) = match mutation {
        Some(m) => (
            "TSCRAP003",
            "Bug Risk",
            format!(
                "{} has {} surviving and {} uncovered mutants; mutation gate failed (CRAP {:.3}, threshold {threshold})",
                f.name, m.survived, m.no_coverage, f.crap
            ),
        ),
        None => (
            "TSCRAP001",
            "Complexity",
            format!(
                "{} has CRAP {:.3} (threshold {threshold}; complexity {}, coverage {:.1}%)",
                f.name,
                f.crap,
                f.complexity,
                f.coverage * 100.0
            ),
        ),
    };
    Issue {
        kind: "issue",
        check_name,
        description,
        categories: [category],
        severity: "major",
        fingerprint: fingerprints.next(check_name, &f.path, &f.identity.to_string()),
        location: Location {
            path: &f.path,
            lines: Lines {
                begin: f.line,
                end: f.end_line,
            },
        },
    }
}

pub(super) fn write(report: &Report, mut writer: impl Write) -> anyhow::Result<()> {
    serde_json::to_writer_pretty(&mut writer, &Issues(report))?;
    writer.write_all(b"\n")?;
    Ok(())
}
