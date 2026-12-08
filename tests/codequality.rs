//! `--format codequality`: GitLab Code Quality issues for failing functions and
//! unparsable files, with fingerprints that follow the function, not its line.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn ts_crap(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ts-crap"))
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

fn issues(root: &Path, args: &[&str]) -> Vec<Value> {
    let out = ts_crap(root, &[&["--format", "codequality"][..], args].concat());
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    match serde_json::from_slice(&out.stdout).unwrap() {
        Value::Array(issues) => issues,
        other => panic!("not an array: {other}"),
    }
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project")
}

#[test]
fn each_failing_function_is_one_issue() {
    let out = ts_crap(&fixture(), &["--format", "codequality"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    let report = String::from_utf8(out.stdout).unwrap();
    // SHA-256 of the path and qualified name: no line, so moves keep it.
    let fingerprint = hex::encode(Sha256::digest("function\0complex.ts\0classify"));
    assert_eq!(
        report,
        format!(
            r#"[
  {{
    "type": "issue",
    "check_name": "TSCRAP001",
    "description": "classify has CRAP 20.000 (threshold 10; complexity 4, coverage 0.0%)",
    "categories": [
      "Complexity"
    ],
    "severity": "major",
    "fingerprint": "{fingerprint}",
    "location": {{
      "path": "complex.ts",
      "lines": {{
        "begin": 1,
        "end": 6
      }}
    }}
  }}
]
"#
        )
    );

    let passing = ts_crap(
        &fixture(),
        &["--format", "codequality", "--threshold", "20"],
    );
    assert_eq!(passing.status.code(), Some(0), "{passing:?}");
    assert_eq!(String::from_utf8(passing.stdout).unwrap(), "[]\n");
}

#[test]
fn unparsable_files_are_issues_but_the_unlocated_completeness_gate_is_not() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("ok.ts"),
        "export function ok() { return 1; }\n",
    )
    .unwrap();
    fs::write(dir.path().join("broken.ts"), "export function broken( {\n").unwrap();
    let issues = issues(
        dir.path(),
        &["--on-syntax-error", "report", "--require-coverage"],
    );
    assert_eq!(issues.len(), 1, "{issues:?}");
    let issue = &issues[0];
    assert_eq!(issue["check_name"], "TSCRAP002");
    assert_eq!(issue["severity"], "critical");
    assert_eq!(issue["location"]["path"], "broken.ts");
    assert_eq!(issue["location"]["lines"]["begin"], 1);
    assert_eq!(
        issue["description"],
        "Not scored: invalid TypeScript syntax in broken.ts:1:1 (UTF-8 byte column)"
    );
}

const COMPLEX: &str = "export function pick(a: boolean, b: boolean) { if (a) return 1; if (b) return 2; return 0; }\n";

/// (line, fingerprint) of each issue for `source`, with optional line coverage.
fn fingerprints(dir: &Path, source: &str, covered: &[u32]) -> Vec<(u64, String)> {
    fs::write(dir.join("pick.ts"), source).unwrap();
    let coverage = dir.join("coverage.json");
    let lines: serde_json::Map<_, _> = covered
        .iter()
        .map(|line| (line.to_string(), Value::from(1)))
        .collect();
    fs::write(
        &coverage,
        serde_json::json!({"version": 1, "files": {"pick.ts": {
            "sha256": hex::encode(Sha256::digest(source.as_bytes())),
            "lines": lines
        }}})
        .to_string(),
    )
    .unwrap();
    let coverage = coverage.to_str().unwrap();
    issues(dir, &["--threshold", "5", "--coverage", coverage])
        .iter()
        .map(|issue| {
            (
                issue["location"]["lines"]["begin"].as_u64().unwrap(),
                issue["fingerprint"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn named_fingerprints_survive_moves_and_edits() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let original = fingerprints(dir, COMPLEX, &[]);
    let moved = fingerprints(dir, &format!("\n\n{COMPLEX}"), &[]);
    let edited = fingerprints(dir, &COMPLEX.replace("return 0", "return 9"), &[]);
    let renamed = fingerprints(dir, &COMPLEX.replace("pick", "choose"), &[]);
    assert_eq!(original.len(), 1);
    assert_eq!((original[0].0, moved[0].0), (1, 3));
    assert_eq!(original[0].1, moved[0].1);
    assert_eq!(original[0].1, edited[0].1);
    assert_ne!(original[0].1, renamed[0].1);
}

#[test]
fn identical_anonymous_functions_get_distinct_fingerprints_whatever_their_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let arrow = "  (a: boolean, b: boolean) => {\n    if (a) return 1;\n    if (b) return 2;\n    return 0;\n  },\n";
    let source = format!("export const p = [\n{arrow}{arrow}];\n");
    let both = fingerprints(dir, &source, &[]);
    assert_eq!(both.len(), 2, "{both:?}");
    assert_ne!(both[0].1, both[1].1, "{both:?}");
    // Covering the first arrow makes it pass; the second keeps its fingerprint.
    let second = fingerprints(dir, &source, &[3, 4, 5]);
    assert_eq!(second, vec![both[1].clone()]);
    // Anonymous names embed their position, so moves fall back to identity.
    let moved = fingerprints(dir, &format!("\n{source}"), &[]);
    assert_eq!(
        moved.iter().map(|(_, f)| f).collect::<Vec<_>>(),
        both.iter().map(|(_, f)| f).collect::<Vec<_>>()
    );
}

#[test]
fn code_quality_rejects_navigation_but_complete_reports_ignore_it() {
    for args in [
        &["--only-failing"][..],
        &["--sort", "crap"][..],
        &["--top", "1"][..],
    ] {
        let out = ts_crap(
            &fixture(),
            &[&["--format", "codequality"][..], args].concat(),
        );
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(
                "--only-failing, --sort crap and --top are not supported in Code Quality format"
            ),
            "{args:?}: {out:?}"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gl-code-quality.json");
    let out = ts_crap(
        &fixture(),
        &[
            "--only-failing",
            "--sort",
            "crap",
            "--top",
            "1",
            "--report",
            &format!("codequality={}", path.display()),
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        fs::read(&path).unwrap(),
        ts_crap(&fixture(), &["--format", "codequality"]).stdout
    );
}

#[test]
fn descriptions_carry_the_function_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let source = "export function pick(a: boolean, b: boolean) {\n  if (a) return 1;\n  if (b) return 2;\n  return 0;\n}\n";
    fs::write(dir.path().join("pick.ts"), source).unwrap();
    let coverage = dir.path().join("coverage.json");
    fs::write(
        &coverage,
        serde_json::json!({"version": 1, "files": {"pick.ts": {
            "sha256": hex::encode(Sha256::digest(source.as_bytes())),
            "lines": {"2": 1, "3": 1, "4": 0}
        }}})
        .to_string(),
    )
    .unwrap();
    let args = ["--coverage", coverage.to_str().unwrap(), "--threshold", "1"];
    let json = ts_crap(dir.path(), &[&["--format", "json"][..], &args].concat());
    let json: Value = serde_json::from_slice(&json.stdout).unwrap();
    let f = &json["functions"][0];
    let coverage = f["coverage"].as_f64().unwrap();
    assert!(coverage > 0.0 && coverage < 1.0, "{f}");
    let issues = issues(dir.path(), &args);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(
        issues[0]["description"],
        format!(
            "pick has CRAP {:.3} (threshold 1; complexity {}, coverage {:.1}%)",
            f["crap"].as_f64().unwrap(),
            f["complexity"],
            coverage * 100.0
        )
    );
}
