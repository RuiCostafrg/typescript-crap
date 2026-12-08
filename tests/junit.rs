//! `--format junit`: one test case per function, per unparsable file, and for
//! the completeness gate, failing exactly where SARIF reports a result.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use quick_xml::{Reader, events::Event};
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

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project")
}

#[test]
fn every_function_is_a_test_case_and_only_gate_failures_fail() {
    let out = ts_crap(&fixture(), &["--format", "junit"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="ts-crap" tests="4" failures="1" errors="0">
  <testsuite name="ts-crap" tests="4" failures="1" errors="0" skipped="0">
    <properties>
      <property name="threshold" value="10"/>
      <property name="files-scanned" value="2"/>
      <property name="gate" value="fail"/>
    </properties>
    <testcase classname="complex.ts" name="classify (1:8)" file="complex.ts" line="1">
      <failure type="TSCRAP001" message="CRAP 20.000 exceeds threshold 10">complexity 4, coverage 0.0%, CRAP 20.000</failure>
    </testcase>
    <testcase classname="simple.ts" name="identity (1:8)" file="simple.ts" line="1"/>
    <testcase classname="simple.ts" name="choose (5:23)" file="simple.ts" line="5"/>
    <testcase classname="ts-crap" name="coverage completeness"/>
  </testsuite>
</testsuites>
"#
    );

    let passing = ts_crap(&fixture(), &["--format", "junit", "--threshold", "20"]);
    assert_eq!(passing.status.code(), Some(0), "{passing:?}");
    let passing = String::from_utf8(passing.stdout).unwrap();
    assert!(
        passing.contains(r#"<testsuites name="ts-crap" tests="4" failures="0" errors="0">"#),
        "{passing}"
    );
    for property in [
        r#"<property name="threshold" value="20"/>"#,
        r#"<property name="gate" value="pass"/>"#,
    ] {
        assert!(passing.contains(property), "{property}\n---\n{passing}");
    }
    assert!(!passing.contains("<failure"), "{passing}");
}

#[test]
fn unparsable_files_and_missing_coverage_fail_their_own_test_cases() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("ok.ts"),
        "export function ok() { return 1; }\n",
    )
    .unwrap();
    fs::write(dir.path().join("broken.ts"), "export function broken( {\n").unwrap();
    let out = ts_crap(
        dir.path(),
        &[
            "--format",
            "junit",
            "--on-syntax-error",
            "report",
            "--require-coverage",
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = String::from_utf8(out.stdout).unwrap();
    for expected in [
        r#"<testsuite name="ts-crap" tests="3" failures="2" errors="0" skipped="0">"#,
        r#"<testcase classname="ok.ts" name="ok (1:8)" file="ok.ts" line="1"/>"#,
        r#"<testcase classname="broken.ts" name="parse" file="broken.ts" line="1">
      <failure type="TSCRAP002" message="Not scored: invalid TypeScript syntax in broken.ts:1:1 (UTF-8 byte column)"/>
    </testcase>"#,
        r#"<testcase classname="ts-crap" name="coverage completeness">
      <failure type="TSCRAP002" message="Incomplete selection: 2 files and 1 functions missing coverage; 1 files not scored"/>
    </testcase>"#,
    ] {
        assert!(report.contains(expected), "{expected}\n---\n{report}");
    }
}

#[test]
fn names_and_paths_are_escaped_into_well_formed_xml() {
    let dir = tempfile::tempdir().unwrap();
    let filename = if cfg!(windows) {
        "quote'& ü.ts"
    } else {
        "quote'&<file>.ts"
    };
    fs::write(
        dir.path().join(filename),
        "export const obj = { ['<script>\"x\"</script>'](flag: boolean) { if(flag) return 1; if(!flag) return 2; return 0; } };",
    )
    .unwrap();
    let out = ts_crap(dir.path(), &["--format", "junit"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(!report.contains("<script>"), "{report}");
    let mut reader = Reader::from_str(&report);
    let mut cases = Vec::new();
    let mut failures = 0;
    loop {
        match reader.read_event().unwrap() {
            Event::Start(e) | Event::Empty(e) => {
                let attributes: Vec<_> = e
                    .attributes()
                    .map(|a| {
                        let a = a.unwrap();
                        (
                            a.key.as_ref().to_owned(),
                            a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                .unwrap()
                                .into_owned(),
                        )
                    })
                    .collect();
                match e.name().as_ref() {
                    "testcase" => cases.push(attributes),
                    "failure" => failures += 1,
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let value = |case: &[(String, String)], key: &str| {
        case.iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    assert_eq!(cases.len(), 2, "{report}");
    assert_eq!(value(&cases[0], "classname"), filename);
    assert_eq!(value(&cases[0], "file"), filename);
    assert_eq!(
        value(&cases[0], "name"),
        "['<script>\"x\"</script>'] (1:22)",
        "{report}"
    );
    assert_eq!(failures, 1, "{report}");
}

#[test]
fn junit_rejects_navigation_but_complete_reports_ignore_it() {
    for args in [
        &["--only-failing"][..],
        &["--sort", "crap"][..],
        &["--top", "1"][..],
    ] {
        let out = ts_crap(&fixture(), &[&["--format", "junit"][..], args].concat());
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(
                "--only-failing, --sort crap and --top are not supported in JUnit format"
            ),
            "{args:?}: {out:?}"
        );
    }
    // The default order is accepted, as with SARIF.
    let explicit = ts_crap(&fixture(), &["--format", "junit", "--sort", "path"]);
    assert_eq!(explicit.status.code(), Some(1), "{explicit:?}");
    assert_eq!(
        explicit.stdout,
        ts_crap(&fixture(), &["--format", "junit"]).stdout
    );
    let dir = tempfile::tempdir().unwrap();
    let junit = dir.path().join("crap.xml");
    let out = ts_crap(
        &fixture(),
        &[
            "--only-failing",
            "--top",
            "1",
            "--report",
            &format!("junit={}", junit.display()),
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        fs::read(&junit).unwrap(),
        ts_crap(&fixture(), &["--format", "junit"]).stdout
    );
}
