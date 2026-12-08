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

/// Fingerprints follow a function's qualified name, or its token identity when
/// it is anonymous (whose name embeds its position), never its line, so GitLab
/// keeps tracking a finding when the function moves or is edited. Every
/// function, failing or not, takes the next ordinal for its key, so repeats stay
/// unique and a sibling's outcome never shifts another's fingerprint.
#[derive(Default)]
struct Fingerprints(HashMap<String, usize>);
impl Fingerprints {
    fn function(&mut self, f: &FunctionScore) -> String {
        if f.name.starts_with("<anonymous@") {
            self.next("function", &f.path, &f.identity.to_string())
        } else {
            self.next("function", &f.path, &f.name)
        }
    }

    fn next(&mut self, kind: &str, path: &str, subject: &str) -> String {
        let key = format!("{kind}\0{path}\0{subject}");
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
            let fingerprint = fingerprints.function(f);
            if f.failed {
                let evidence = mutation.map(|m| &m[index]).filter(|m| m.failed);
                sequence.serialize_element(&function_issue(
                    f,
                    report.threshold,
                    evidence,
                    fingerprint,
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
                fingerprint: fingerprints.next("unparsed", &e.path, ""),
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
    fingerprint: String,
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
        fingerprint,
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
