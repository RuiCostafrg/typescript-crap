#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[allow(dead_code)]
mod common;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};
use ts_crap::{ScanOptions, scan};

const SOURCE: &str =
    "export function choose(value: boolean) {\n  if (value) return 1;\n  return 0;\n}\n";

#[cfg(any(unix, windows))]
#[test]
/// A present broken policy link must never relax any configured gate or publish outputs.
fn dangling_default_policy_links_fail_closed_in_library_and_cli() {
    for policy in [
        json!({"version":1,"threshold":0}),
        json!({"version":1,"threshold":100,"require_coverage":true}),
        json!({"version":1,"exclude":["**"],"fail_on_empty":true}),
    ] {
        let project = common::project(&[("a.ts", SOURCE)]);
        let root = project.path();
        let target = root.join("policy.json");
        let link = root.join("ts-crap.json");
        let options = ScanOptions {
            root: root.into(),
            ..Default::default()
        };
        assert!(!scan(&options).unwrap().failed);
        fs::write(&target, policy.to_string()).unwrap();
        #[cfg(unix)]
        let created = std::os::unix::fs::symlink(&target, &link);
        #[cfg(windows)]
        let created = std::os::windows::fs::symlink_file(&target, &link);
        if let Err(error) = created {
            assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
            eprintln!("config symlink creation unavailable: {error}");
            return;
        }
        assert!(scan(&options).unwrap().failed);
        cli(root, &[], 1);
        fs::remove_file(&target).unwrap();
        assert_eq!(
            scan(&options).unwrap_err().to_string(),
            "cannot read project configuration"
        );
        let report = root.join("report.json");
        let baseline = root.join("baseline.json");
        fs::write(&report, "old report").unwrap();
        fs::write(&baseline, "old baseline").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
            .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
            .arg("--root")
            .arg(root)
            .arg("--output")
            .arg(&report)
            .arg("--write-baseline")
            .arg(&baseline)
            .args([
                "--threshold",
                "100",
                "--require-coverage=false",
                "--fail-on-empty=false",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("cannot read project configuration")
        );
        assert_eq!(fs::read_to_string(report).unwrap(), "old report");
        assert_eq!(fs::read_to_string(baseline).unwrap(), "old baseline");
        fs::remove_file(link).unwrap();
        assert!(!scan(&options).unwrap().failed);
        let explicit = ScanOptions {
            config: Some(target),
            ..options
        };
        assert_eq!(
            scan(&explicit).unwrap_err().to_string(),
            "cannot read project configuration"
        );
    }
}

fn config(root: &Path, value: Value) {
    fs::write(root.join("ts-crap.json"), value.to_string()).unwrap();
}

fn cli(root: &Path, args: &[&str], status: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .arg("--root")
        .arg(root)
        .args(["--format", "json"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn omitted_gates_keep_defaults_and_threshold_overrides_are_explicit() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    for policy in [
        None,
        Some(json!({"version":1})),
        Some(json!({"version":1,"include":["a.ts"],"exclude":[]})),
    ] {
        if let Some(policy) = policy {
            config(root, policy);
        }
        let report = cli(root, &[], 0);
        assert_eq!(report["threshold"], 10.0);
        assert_eq!(report["functions"][0]["crap"], 6.0);
    }
    config(root, json!({"version":1,"threshold":5}));
    assert_eq!(cli(root, &[], 1)["threshold"], 5.0);
    // An explicit value equal to the old default must still override config.
    assert_eq!(cli(root, &["--threshold", "10"], 0)["threshold"], 10.0);
    config(root, json!({"version":1,"threshold":100}));
    assert_eq!(cli(root, &["--threshold", "0"], 1)["threshold"], 0.0);
    config(root, json!({"version":1,"threshold":6}));
    assert_eq!(cli(root, &[], 0)["threshold"], 6.0);
    config(root, json!({"version":1,"threshold":5.5}));
    assert_eq!(cli(root, &[], 1)["threshold"], 5.5);
}

#[test]
fn coverage_boolean_inherits_and_supports_both_explicit_overrides() {
    let project = common::project(&[("src/a.ts", SOURCE)]);
    let root = project.path();
    config(
        root,
        json!({"version":1,"threshold":100,"require_coverage":true}),
    );
    let inherited = cli(root, &[], 1);
    assert_eq!(inherited["completeness_failed"], true);
    assert_eq!(inherited["functions"][0]["failed"], false);
    assert_eq!(
        cli(root, &["--require-coverage=false", "src"], 0)["functions_missing_coverage"],
        1
    );
    assert_eq!(
        cli(root, &["--require-coverage=true"], 1)["completeness_failed"],
        true
    );
    config(root, json!({"version":1,"require_coverage":false}));
    cli(root, &[], 0);
    // A bare boolean flag must not consume the following positional path.
    assert_eq!(
        cli(root, &["--require-coverage", "src"], 1)["files_scanned"],
        1
    );
}

#[test]
fn empty_policy_handles_type_only_and_excluded_sources() {
    let project =
        common::project(&[("types.ts", "export interface OnlyTypes { value: string }\n")]);
    let root = project.path();
    config(root, json!({"version":1,"fail_on_empty":true}));
    assert_eq!(cli(root, &[], 1)["files_scanned"], 1);
    assert_eq!(
        cli(root, &["--fail-on-empty=false"], 0)["completeness_failed"],
        false
    );
    config(root, json!({"version":1,"fail_on_empty":false}));
    cli(root, &[], 0);
    cli(root, &["--fail-on-empty"], 1);
    cli(root, &["--fail-on-empty=true"], 1);
    config(
        root,
        json!({"version":1,"exclude":["**"],"fail_on_empty":true,"require_coverage":true}),
    );
    assert_eq!(cli(root, &[], 1)["files_scanned"], 0);
    // Coverage requirements alone do not turn an empty selection into a failure.
    cli(root, &["--fail-on-empty=false"], 0);
}

#[test]
fn cli_rejects_invalid_boolean_overrides() {
    let project = common::project(&[("a.ts", SOURCE)]);
    for flag in ["--require-coverage", "--fail-on-empty"] {
        for value in ["yes", "0", "null", ""] {
            let output = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
                .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
                .arg("--root")
                .arg(project.path())
                .arg(format!("{flag}={value}"))
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(output.stdout.is_empty());
        }
    }
}

#[test]
fn rust_scan_options_use_the_same_inheritance_and_false_overrides() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    config(
        root,
        json!({"version":1,"threshold":0,"require_coverage":true,"fail_on_empty":true}),
    );
    let mut options = ScanOptions {
        root: root.into(),
        ..Default::default()
    };
    let report = scan(&options).unwrap();
    assert_eq!(report.threshold, 0.0);
    assert!(report.failed && report.completeness_failed);
    options.threshold = Some(10.0);
    options.require_coverage = Some(false);
    assert!(!scan(&options).unwrap().failed);
    options.exclude = vec!["**".into()];
    assert!(scan(&options).unwrap().failed);
    options.fail_on_empty = Some(false);
    assert!(!scan(&options).unwrap().failed);
}

#[test]
fn configured_gate_distinguishes_full_zero_missing_and_stale_evidence() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    config(
        root,
        json!({"version":1,"threshold":2,"require_coverage":true}),
    );
    let evidence = |lines: Value| {
        json!({"version":1,"files":{"a.ts":{
            "sha256":hex::encode(Sha256::digest(SOURCE.as_bytes())),"lines":lines
        }}})
    };
    let coverage = root.join("coverage.json");
    fs::write(&coverage, evidence(json!({"2":1,"3":1})).to_string()).unwrap();
    let args = ["--coverage", coverage.to_str().unwrap()];
    assert_eq!(cli(root, &args, 0)["functions"][0]["coverage"], 1.0);
    fs::write(&coverage, evidence(json!({"2":1,"3":0})).to_string()).unwrap();
    let uncovered = cli(root, &args, 1);
    assert_eq!(uncovered["functions_missing_coverage"], 0);
    assert_eq!(uncovered["completeness_failed"], false);
    fs::write(&coverage, evidence(json!({"2":1})).to_string()).unwrap();
    assert_eq!(cli(root, &args, 1)["completeness_failed"], true);
    fs::write(root.join("a.ts"), format!("{SOURCE}// changed\n")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SHA256 mismatch"));
}

#[test]
fn invalid_policy_is_rejected_even_when_cli_would_override_it() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    let destination = root.join("report.json");
    fs::write(&destination, "previous report").unwrap();
    for raw in [
        r#"{"version":1,"threshold":-1}"#,
        r#"{"version":1,"threshold":null}"#,
        r#"{"version":1,"threshold":"10"}"#,
        r#"{"version":1,"threshold":true}"#,
        r#"{"version":1,"threshold":1e999}"#,
        r#"{"version":1,"require_coverage":"true"}"#,
        r#"{"version":1,"require_coverage":null}"#,
        r#"{"version":1,"fail_on_empty":1}"#,
        r#"{"version":1,"fail_on_empty":null}"#,
        r#"{"version":1,"threshold":0,"threshold":10}"#,
        r#"{"version":1,"require_coverage":true,"require_coverage":false}"#,
        r#"{"version":1,"unknown_policy":false}"#,
        r#"{"version":2,"threshold":10}"#,
        r#"{"threshold":10}"#,
    ] {
        fs::write(root.join("ts-crap.json"), raw).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
            .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
            .arg("--root")
            .arg(root)
            .args([
                "--threshold",
                "100",
                "--require-coverage=false",
                "--fail-on-empty=false",
                "--output",
            ])
            .arg(&destination)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{raw}: {output:?}");
        assert!(output.stdout.is_empty(), "{raw}");
        assert_eq!(
            fs::read_to_string(&destination).unwrap(),
            "previous report",
            "{raw}"
        );
    }
}

#[test]
fn explicit_config_is_caller_relative_and_selection_precedence_is_preserved() {
    let project = common::project(&[
        ("src/a.ts", SOURCE),
        ("src/b.ts", "export function b(){ return 0; }"),
    ]);
    let root = project.path();
    let caller = tempfile::tempdir().unwrap();
    fs::write(
        caller.path().join("policy.json"),
        json!({
            "version":1,"threshold":0,"require_coverage":true,
            "include":["src/a.ts"],"exclude":["src/b.ts"]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(caller.path().join("ts-crap.json"), "invalid caller config").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_ts-crap"));
    command
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .current_dir(caller.path())
        .arg("--root")
        .arg(root)
        .args(["--format", "json"]);
    assert!(command.output().unwrap().status.success());
    let output = command
        .args([
            "--config",
            "policy.json",
            "--threshold",
            "10",
            "--require-coverage=false",
            "--include",
            "src/*.ts",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["files_scanned"], 1);
    assert_eq!(report["functions"][0]["name"], "choose");
    assert_eq!(report["threshold"], 10.0);
}

#[test]
fn baseline_uses_resolved_threshold_and_cannot_suppress_configured_completeness() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    let baseline = root.join("baseline.json");
    config(root, json!({"version":1,"threshold":6}));
    cli(root, &["--write-baseline", baseline.to_str().unwrap()], 0);
    let snapshot: Value = serde_json::from_slice(&fs::read(&baseline).unwrap()).unwrap();
    assert_eq!(snapshot["threshold"], 6.0);
    config(root, json!({"version":1,"threshold":5}));
    let output = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .arg("--root")
        .arg(root)
        .arg("--baseline")
        .arg(&baseline)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    cli(
        root,
        &["--baseline", baseline.to_str().unwrap(), "--threshold", "6"],
        0,
    );
    config(
        root,
        json!({"version":1,"threshold":6,"require_coverage":true}),
    );
    let report = cli(root, &["--baseline", baseline.to_str().unwrap()], 1);
    assert_eq!(report["completeness_failed"], true);
    assert_eq!(report["functions"][0]["failed"], false);
}

fn paths(report: &Value) -> Vec<String> {
    let mut paths: Vec<String> = report["functions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap().to_owned())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

#[test]
/// A real nested build/ source directory is skipped by default and selectable by policy.
fn excluded_directories_replace_the_default_list() {
    let project = common::project(&[
        ("src/a.ts", SOURCE),
        ("src/build/b.ts", SOURCE),
        ("src/dist/c.ts", SOURCE),
        ("node_modules/pkg/d.ts", SOURCE),
        ("coverage/e.ts", SOURCE),
    ]);
    let root = project.path();
    assert_eq!(paths(&cli(root, &[], 0)), ["src/a.ts"]);
    config(
        root,
        json!({"version":1,"excluded_directories":["node_modules","coverage","dist"]}),
    );
    assert_eq!(paths(&cli(root, &[], 0)), ["src/a.ts", "src/build/b.ts"]);
    // An explicitly selected file in a still-excluded directory is an error, not a skip.
    let output = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .arg("--root")
        .arg(root)
        .arg("src/dist/c.ts")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("excluded directory"));
    assert_eq!(
        paths(&cli(root, &["src/build/b.ts"], 0)),
        ["src/build/b.ts"]
    );
    // An empty list excludes nothing.
    config(root, json!({"version":1,"excluded_directories":[]}));
    assert_eq!(
        paths(&cli(root, &[], 0)),
        [
            "coverage/e.ts",
            "node_modules/pkg/d.ts",
            "src/a.ts",
            "src/build/b.ts",
            "src/dist/c.ts"
        ]
    );
    // The library API applies the same policy.
    config(root, json!({"version":1,"excluded_directories":["src"]}));
    let report = scan(&ScanOptions {
        root: root.into(),
        ..Default::default()
    })
    .unwrap();
    let mut selected: Vec<_> = report.functions.iter().map(|f| &*f.path).collect();
    selected.dedup();
    assert_eq!(selected, ["coverage/e.ts", "node_modules/pkg/d.ts"]);
}

#[test]
fn excluded_directories_entries_must_be_unique_single_names() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    for names in [
        json!([""]),
        json!(["."]),
        json!([".."]),
        json!(["a/b"]),
        json!(["a\\b"]),
        json!(["a\u{0}b"]),
        json!(["build", "build"]),
        json!("build"),
        json!([1]),
    ] {
        config(root, json!({"version":1,"excluded_directories":names}));
        let error = scan(&ScanOptions {
            root: root.into(),
            ..Default::default()
        })
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("invalid project configuration"),
            "{names}: {error:#}"
        );
    }
    // Hidden names and names that merely contain dots are valid.
    config(
        root,
        json!({"version":1,"excluded_directories":[".cache","v1.2",".git"]}),
    );
    assert!(
        !scan(&ScanOptions {
            root: root.into(),
            ..Default::default()
        })
        .unwrap()
        .failed
    );
}

#[test]
/// Exclusions name directories only: a source file with an excluded name is still scanned.
fn excluded_directory_names_never_match_source_files() {
    // A directory named `index.ts` is excluded; a file named `index.ts` is not.
    let project = common::project(&[("src/index.ts", SOURCE), ("lib/index.ts/inner.ts", SOURCE)]);
    let root = project.path();
    config(
        root,
        json!({"version":1,"excluded_directories":["index.ts"]}),
    );
    assert_eq!(paths(&cli(root, &[], 0)), ["src/index.ts"]);
    assert_eq!(paths(&cli(root, &["src/index.ts"], 0)), ["src/index.ts"]);
}

#[test]
fn excluded_directories_reject_an_explicit_null() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    config(root, json!({"version":1,"excluded_directories":null}));
    let error = scan(&ScanOptions {
        root: root.into(),
        ..Default::default()
    })
    .unwrap_err();
    assert!(
        format!("{error:#}").contains("invalid project configuration"),
        "{error:#}"
    );
}

#[test]
fn schema_key_is_accepted_without_changing_the_policy() {
    let project = common::project(&[("a.ts", SOURCE)]);
    let root = project.path();
    config(root, json!({"version":1,"threshold":100}));
    let without = cli(root, &[], 0);
    // Nothing exists at this path: the value must never be resolved.
    config(
        root,
        json!({"$schema":"./missing.schema.json","version":1,"threshold":100}),
    );
    assert_eq!(cli(root, &[], 0), without);
    for value in [json!(null), json!(1), json!({})] {
        config(root, json!({"$schema":value,"version":1}));
        let error = scan(&ScanOptions {
            root: root.into(),
            ..Default::default()
        })
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("invalid project configuration"),
            "{error:#}"
        );
    }
}

#[test]
/// The copyable configuration in docs/CLI.md must do what the text claims.
fn documented_ignore_recipe_keeps_only_sources() {
    let guide = include_str!("../docs/CLI.md").replace("\r\n", "\n");
    let recipe = guide
        .split_once("<!-- recipe: ignore-non-sources -->\n```json\n")
        .and_then(|(_, rest)| rest.split_once("\n```"))
        .map(|(recipe, _)| recipe)
        .expect("docs/CLI.md lost the ignore recipe");
    let sources = ["src/app.ts", "src/contest.ts", "src/generator.ts"];
    let ignored = [
        "src/__fixtures__/user.ts",
        "src/__generated__/graphql.ts",
        "src/__mocks__/fs.ts",
        "src/__tests__/app.ts",
        "src/api.mock.ts",
        "src/api/client.gen.ts",
        "src/api/types.generated.ts",
        "src/app.spec.tsx",
        "src/app.test.ts",
        "src/generated/client.mts",
        "src/mocks/handlers.ts",
        "src/user.fixture.ts",
        "spec/helpers.ts",
        "specs/setup.ts",
        "tests/helpers.ts",
        "vitest.config.ts",
    ];
    let files: Vec<_> = sources
        .iter()
        .chain(&ignored)
        .map(|path| (*path, SOURCE))
        .collect();
    let project = common::project(&files);
    let root = project.path();
    let flags = ["--threshold", "100"];
    assert_eq!(paths(&cli(root, &flags, 0)).len(), files.len());
    config(root, serde_json::from_str(recipe).unwrap());
    assert_eq!(paths(&cli(root, &flags, 0)), sources);
}

#[test]
/// A directory walk reports the same paths, and protects the same inputs, as
/// selecting every file explicitly (which always resolves each path in full).
fn walked_and_explicit_selection_agree_on_unicode_and_mixed_case_names() {
    let files = [
        // Names that differ only in case would collide on macOS and Windows.
        "Src/CamelCase/MiXeD.ts",
        "lower/deep/er/est.ts",
        "Ünï cödé/naïve.ts",
        "e\u{301}cole/de\u{301}ja\u{300}.tsx",
        "日本語/ファイル.mts",
        "UPPER/Index.CTS",
    ];
    let project = common::project(&files.iter().map(|file| (*file, SOURCE)).collect::<Vec<_>>());
    let root = project.path();
    let walked = scan(&ScanOptions {
        root: root.into(),
        ..Default::default()
    })
    .unwrap();
    let explicit = scan(&ScanOptions {
        root: root.into(),
        paths: files[..5].iter().map(Into::into).collect(),
        ..Default::default()
    })
    .unwrap();
    let names = |report: &ts_crap::Report| -> Vec<String> {
        report
            .functions
            .iter()
            .map(|f| f.path.to_string())
            .collect()
    };
    // `.CTS` is not a supported extension, so five files are scanned.
    assert_eq!(walked.files_scanned, 5);
    assert_eq!(names(&walked), names(&explicit));
    let mut expected: Vec<String> = files[..5].iter().map(|file| (*file).to_owned()).collect();
    expected.sort();
    let mut reported = names(&walked);
    reported.sort();
    assert_eq!(reported, expected);
    for file in &files[..5] {
        let canonical = root.join(file).canonicalize().unwrap();
        assert!(walked.is_source_path(&canonical), "{file}");
        assert!(explicit.is_source_path(&canonical), "{file}");
    }
    assert!(!walked.is_source_path(&root.join("UPPER/Index.CTS")));
}

#[test]
/// Excluded names apply below the selected directory, never to the project root
/// or the selected directory's own path above the root.
fn excluded_names_do_not_apply_to_the_root_or_a_selected_directory_name() {
    let parent = common::project(&[
        ("build/src/a.ts", SOURCE),
        ("build/src/target/b.ts", SOURCE),
        ("build/lib/c.ts", SOURCE),
    ]);
    let root = parent.path().join("build");
    assert_eq!(paths(&cli(&root, &[], 0)), ["lib/c.ts", "src/a.ts"]);
    assert_eq!(paths(&cli(&root, &["src"], 0)), ["src/a.ts"]);
    // A selected directory that is itself excluded selects nothing.
    assert_eq!(paths(&cli(&root, &["src/target"], 0)), Vec::<String>::new());
}
