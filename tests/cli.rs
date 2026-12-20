#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::TempDir;
fn at(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ts-crap"))
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .args(["--root", root.to_str().unwrap()])
        .args(args)
        .output()
        .unwrap()
}
fn json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{e}: {} / {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}
fn project(files: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, source) in files {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, source).unwrap();
    }
    dir
}

#[test]
fn duplicate_coverage_is_an_input_error_and_preserves_the_previous_report() {
    use sha2::{Digest, Sha256};
    let source = "export function f(a:boolean,b:boolean){if(a)return 1;if(b)return 2;return 0;}\n";
    let dir = project(&[("a.ts", source)]);
    let coverage = dir.path().join("coverage.json");
    let output = dir.path().join("report.json");
    let hash = hex::encode(Sha256::digest(source.as_bytes()));
    let file = |lines: &str| format!(r#"{{"sha256":"{hash}","lines":{lines}}}"#);
    let run = || {
        at(
            dir.path(),
            &[
                "--coverage",
                coverage.to_str().unwrap(),
                "--require-coverage",
                "--format",
                "json",
                "--output",
                output.to_str().unwrap(),
            ],
        )
    };
    // Controls prove the same selected function passes with hits and fails
    // without them; malformed duplicate evidence must use the input-error exit.
    for (lines, exit) in [(r#"{"1":1}"#, 0), (r#"{"1":0}"#, 1)] {
        let file = file(lines);
        fs::write(
            &coverage,
            format!(r#"{{"version":1,"files":{{"a.ts":{file}}}}}"#),
        )
        .unwrap();
        let result = run();
        assert_eq!(result.status.code(), Some(exit), "{result:?}");
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
        assert_eq!(report["failed"], exit == 1);
    }
    let zero = file(r#"{"1":0}"#);
    let hit = file(r#"{"1":1}"#);
    for entries in [
        format!(r#""a.ts":{}"#, file(r#"{"1":0,"1":1}"#)),
        format!(r#""a.ts":{}"#, file(r#"{"1":1,"1":0}"#)),
        format!(r#""a.ts":{zero},"a.ts":{hit}"#),
        format!(r#""a.ts":{hit},"a.ts":{zero}"#),
    ] {
        fs::write(
            &coverage,
            format!(r#"{{"version":1,"files":{{{entries}}}}}"#),
        )
        .unwrap();
        fs::write(&output, "previous complete report").unwrap();
        let result = run();
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("duplicate coverage"));
        assert!(result.stdout.is_empty());
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            "previous complete report"
        );
    }
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project")
}

#[test]
fn config_destinations_are_reserved_before_the_config_exists() {
    for flag in ["--output", "--write-baseline"] {
        for explicit in [false, true] {
            for existing in [false, true] {
                let dir = project(&[("a.ts", "export function f(){return 1;}")]);
                let config = dir.path().join(if explicit {
                    "custom.json"
                } else {
                    "ts-crap.json"
                });
                let original = r#"{"version":1}"#;
                if existing {
                    fs::write(&config, original).unwrap();
                }
                // An equivalent spelling must not evade absent-path checks.
                let destination = dir.path().join(".").join(config.file_name().unwrap());
                let mut args = vec![flag, destination.to_str().unwrap()];
                if explicit {
                    args.extend(["--config", config.to_str().unwrap()]);
                }
                let result = at(dir.path(), &args);
                assert_eq!(
                    result.status.code(),
                    Some(2),
                    "{flag}, {explicit}, {existing}: {result:?}"
                );
                assert!(
                    String::from_utf8_lossy(&result.stderr).contains("cannot overwrite"),
                    "{result:?}"
                );
                assert!(result.stdout.is_empty());
                if existing {
                    assert_eq!(fs::read_to_string(&config).unwrap(), original);
                } else {
                    assert!(!config.exists());
                }
                assert_eq!(at(dir.path(), &[]).status.code(), Some(0));
            }
        }
    }
}

#[test]
fn explicit_config_does_not_release_the_default_config_destination() {
    let dir = project(&[
        ("a.ts", "export function f(){return 1;}"),
        ("custom.json", r#"{"version":1}"#),
    ]);
    let config = dir.path().join("custom.json");
    for flag in ["--output", "--write-baseline"] {
        let destination = dir.path().join("ts-crap.json");
        let out = at(
            dir.path(),
            &[
                "--config",
                config.to_str().unwrap(),
                flag,
                destination.to_str().unwrap(),
            ],
        );
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(!destination.exists());
        assert_eq!(fs::read_to_string(&config).unwrap(), r#"{"version":1}"#);
        let ordinary = dir.path().join("report.json");
        assert_eq!(
            at(
                dir.path(),
                &[
                    "--config",
                    config.to_str().unwrap(),
                    flag,
                    ordinary.to_str().unwrap()
                ]
            )
            .status
            .code(),
            Some(0)
        );
    }
}

#[cfg(unix)]
#[test]
fn missing_config_destination_is_protected_through_directory_aliases() {
    use std::os::unix::fs::symlink;
    let dir = project(&[("a.ts", "export function f(){return 1;}")]);
    let parent = tempfile::tempdir().unwrap();
    let alias = parent.path().join("project-alias");
    symlink(dir.path(), &alias).unwrap();
    for flag in ["--output", "--write-baseline"] {
        let destination = alias.join("ts-crap.json");
        let out = at(dir.path(), &[flag, destination.to_str().unwrap()]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(!destination.exists());
    }
    assert_eq!(at(&alias, &[]).status.code(), Some(0));
}

#[cfg(unix)]
#[test]
fn explicit_selection_rejects_links_above_the_immediate_parent() {
    use std::os::unix::fs::symlink;
    let dir = project(&[("real/nested/deep/a.ts", "export function f(){return 1;}")]);
    symlink(dir.path().join("real"), dir.path().join("alias")).unwrap();
    for selection in ["alias/nested/deep/a.ts", "alias/nested/deep"] {
        let out = at(dir.path(), &[selection]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("symbolic link source"));
        assert!(out.stdout.is_empty());
    }
}
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ts-crap"))
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .args(["--root", fixture().to_str().unwrap()])
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn real_typescript_functions_have_known_scores_and_enforced_gate_fails() {
    let out = run(&["--format", "json"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let functions = report["functions"].as_array().unwrap();
    assert_eq!(functions.len(), 3);
    let scores: Vec<_> = functions
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap(),
                f["complexity"].as_u64().unwrap(),
                f["crap"].as_f64().unwrap(),
            )
        })
        .collect();
    assert!(scores.contains(&("identity", 1, 2.0)));
    assert!(scores.contains(&("choose", 2, 6.0)));
    assert!(scores.contains(&("classify", 4, 20.0)));
    assert_eq!(report["failed"], true);
    assert_eq!(functions[0]["path"], "complex.ts");
    assert_eq!(functions[0]["line"], 1);
}

#[test]
fn threshold_is_strict_and_selected_files_are_deduplicated() {
    let out = run(&[
        "simple.ts",
        "simple.ts",
        "--format",
        "json",
        "--threshold",
        "6",
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json(&out)["files_scanned"], 1);
    assert_eq!(json(&out)["functions"].as_array().unwrap().len(), 2);
    assert_eq!(
        run(&["simple.ts", "--threshold", "5.999"]).status.code(),
        Some(1)
    );
    assert_eq!(run(&["--threshold", "20"]).status.code(), Some(0));
    for value in ["-1", "NaN", "inf", "nonsense"] {
        assert_eq!(run(&["--threshold", value]).status.code(), Some(2));
    }
}

#[test]
fn gate_compares_the_raw_score_when_the_displayed_score_equals_the_threshold() {
    use sha2::{Digest, Sha256};
    // Complexity 5 at 60% coverage is 6.6 on paper but 6.6000000000000005 as f64.
    let source = "export function f(a:number){\nif(a===1)a++;\nif(a===2)a++;\nif(a===3)a++;\nif(a===4)a++;\nreturn a;\n}\n";
    let dir = project(&[("a.ts", source)]);
    let coverage = dir.path().join("coverage.json");
    let report = serde_json::json!({"version":1,"files":{"a.ts":{
        "sha256":hex::encode(Sha256::digest(source.as_bytes())),
        "lines":{"2":1,"3":1,"4":1,"5":0,"6":0}
    }}});
    fs::write(&coverage, report.to_string()).unwrap();
    let scan = |threshold: &str, format: &str| {
        at(
            dir.path(),
            &[
                "--coverage",
                coverage.to_str().unwrap(),
                "--threshold",
                threshold,
                "--format",
                format,
            ],
        )
    };

    let text = scan("6.6", "text");
    assert_eq!(text.status.code(), Some(1));
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("60.0%  6.600  FAIL"), "{text}");

    let failing = json(&scan("6.6", "json"));
    assert_eq!(failing["functions"][0]["failed"], true);
    let raw = failing["functions"][0]["crap"].as_f64().unwrap();
    assert!(raw > 6.6, "{raw}");
    // The exact raw score is a tie, and ties pass.
    assert_eq!(scan(&raw.to_string(), "json").status.code(), Some(0));
}

#[test]
fn zero_threshold_is_valid_and_invalid_thresholds_fail_during_argument_parsing() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(at(dir.path(), &["--threshold=0"]).status.code(), Some(0));
    for value in ["-1", "NaN", "inf", "-inf"] {
        let out = at(
            &dir.path().join("nonexistent-root"),
            &[&format!("--threshold={value}")],
        );
        assert_eq!(out.status.code(), Some(2));
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("invalid value"), "{error}");
        assert!(
            error.contains("threshold must be a finite nonnegative number"),
            "{error}"
        );
        assert!(!error.contains("cannot resolve project root"));
    }
}

#[test]
fn real_parser_ignores_strings_comments_types_and_nested_function_branches() {
    let dir = project(&[(
        "shapes.ts",
        r#"
type Choice<T> = T extends string ? true : false;
export function outer() {
  const text = "if (x) { while(true) {} } && || ??";
  // if and while should never count
  function inner(flag: boolean) { if(flag) return 1; return 0; }
  return inner;
}
export class Rules {
  constructor(public enabled: boolean) {}
  check(n: number) { return this.enabled && n > 0 ? n : 0; }
  get active() { return this.enabled; }
  set active(value: boolean) { this.enabled = value; }
}
export const fallback = (a?: number, b?: number) => a ?? b ?? 0;
export const object = { run(a: boolean) { return a || false; } };
export function overload(a: number): number;
export function overload(a: number) { return a; }
"#,
    )]);
    let out = at(dir.path(), &["--format", "json", "--threshold", "100"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value = json(&out);
    let functions = value["functions"].as_array().unwrap();
    let cc = |name: &str| {
        functions.iter().find(|f| f["name"] == name).unwrap()["complexity"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(cc("outer"), 1);
    assert_eq!(cc("outer::inner"), 2);
    assert_eq!(cc("Rules::constructor"), 1);
    assert_eq!(cc("Rules::check"), 3);
    assert_eq!(cc("Rules::active"), 1);
    assert_eq!(cc("fallback"), 3);
    assert_eq!(cc("run"), 2);
    assert_eq!(cc("overload"), 1);
    assert_eq!(functions.len(), 9);
}

#[test]
fn runtime_decisions_have_defined_complexity() {
    let dir = project(&[(
        "flow.ts",
        r#"
function flow(values: number[], flag: boolean) {
  let x = 0;
  for (const n of values) { if (n && flag) x++; }
  for (let i = 0; i < 2; i++) x++;
  while (x < 3) x++;
  do { x--; } while (x > 5);
  try { x++; } catch (error) { x--; }
  switch (x) { case 1: x++; break; case 2: x--; break; default: break; }
  flag ||= x > 1;
  return flag ? x : 0;
}
"#,
    )]);
    let out = at(dir.path(), &["--format", "json", "--threshold", "1000"]);
    assert_eq!(out.status.code(), Some(0));
    // Base + for-of + if + && + for + while + do + catch + 2 cases + ||= + ternary.
    assert_eq!(json(&out)["functions"][0]["complexity"], 12);
    assert_eq!(json(&out)["functions"][0]["crap"], 156.0);
}

#[test]
fn directories_skip_generated_declaration_ignored_and_dependency_files() {
    let dir = project(&[
        ("src/a.ts", "export function a(){ return 1; }"),
        ("src/b.tsx", "export const View = () => <div>Hello</div>;"),
        ("src/c.mts", "export const c = () => 3;"),
        ("src/d.cts", "export function d(){ return 4; }"),
        ("src/types.d.ts", "declare function declared(): void;"),
        ("node_modules/broken.ts", "this isn't valid TypeScript"),
        ("dist/broken.ts", "this isn't valid TypeScript"),
        ("ignored.ts", "this isn't valid TypeScript"),
        (".gitignore", "ignored.ts\n"),
    ]);
    let out = at(dir.path(), &["--format", "json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(json(&out)["files_scanned"], 4);
    assert_eq!(json(&out)["functions"].as_array().unwrap().len(), 4);
    assert_eq!(at(dir.path(), &["src/types.d.ts"]).status.code(), Some(2));
}

#[test]
fn missing_stale_invalid_and_outside_files_are_errors_not_quality_failures() {
    let dir = project(&[("invalid.ts", "function broken( {")]);
    for args in [
        &["gone.ts"][..],
        &["invalid.ts"][..],
        &["../escape.ts"][..],
        &["--diff", "not-a-ref"][..],
    ] {
        let out = at(dir.path(), args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn symlinks_and_existing_outside_sources_cannot_escape_root() {
    use std::os::unix::fs::symlink;
    let dir = project(&[("inside.ts", "export const inside = () => 1;")]);
    let outside = project(&[(
        "outside.ts",
        "export function unsafe(a: boolean,b: boolean){ if(a && b) return 1; return 0; }",
    )]);
    symlink(
        outside.path().join("outside.ts"),
        dir.path().join("link.ts"),
    )
    .unwrap();
    symlink(outside.path(), dir.path().join("linked-dir")).unwrap();
    let out = at(dir.path(), &["--format", "json"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json(&out)["files_scanned"], 1);
    assert_eq!(at(dir.path(), &["link.ts"]).status.code(), Some(2));
    assert_eq!(
        at(
            dir.path(),
            &[outside.path().join("outside.ts").to_str().unwrap()]
        )
        .status
        .code(),
        Some(2)
    );
}

#[cfg(unix)]
#[test]
fn walks_skip_links_at_depth_and_explicit_paths_through_them_still_fail() {
    use std::os::unix::fs::symlink;
    let unsafe_source =
        "export function unsafe(a: boolean,b: boolean){ if(a && b) return 1; return 0; }";
    let dir = project(&[
        ("a/b/c/real.ts", "export const real = () => 1;"),
        ("a/b/c/d/deeper.ts", "export const deeper = () => 1;"),
    ]);
    let outside = project(&[("x/y/outside.ts", unsafe_source)]);
    // A linked directory and a linked file, three and four levels down, inside
    // and outside the project.
    symlink(
        dir.path().join("a/b/c/d"),
        dir.path().join("a/b/c/inside-dir"),
    )
    .unwrap();
    symlink(
        outside.path().join("x"),
        dir.path().join("a/b/c/outside-dir"),
    )
    .unwrap();
    symlink(
        dir.path().join("a/b/c/real.ts"),
        dir.path().join("a/b/c/d/inside.ts"),
    )
    .unwrap();
    symlink(
        outside.path().join("x/y/outside.ts"),
        dir.path().join("a/b/c/d/outside.ts"),
    )
    .unwrap();
    for selection in [vec![], vec!["a"], vec!["a/b/c"]] {
        let mut args = vec!["--format", "json"];
        args.extend(selection);
        let out = at(dir.path(), &args);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        let value = json(&out);
        assert_eq!(value["files_scanned"], 2, "{value}");
        let paths: Vec<_> = value["functions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(paths, ["a/b/c/d/deeper.ts", "a/b/c/real.ts"]);
    }
    for selection in [
        "a/b/c/inside-dir",
        "a/b/c/inside-dir/deeper.ts",
        "a/b/c/outside-dir/y",
        "a/b/c/outside-dir/y/outside.ts",
        "a/b/c/d/inside.ts",
        "a/b/c/d/outside.ts",
    ] {
        let out = at(dir.path(), &[selection]);
        assert_eq!(out.status.code(), Some(2), "{selection}: {out:?}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn job_counts_give_identical_reports_baselines_and_exit_codes_in_every_format() {
    use sha2::{Digest, Sha256};
    let mut files = Vec::new();
    for index in 0..48 {
        let extension = if index % 2 == 0 { "ts" } else { "tsx" };
        let name = if index % 6 == 0 {
            format!("d{index:02}/deeper/f{index:02}.{extension}")
        } else {
            format!("f{index:02}.{extension}")
        };
        let body = if index % 9 == 4 {
            "export function broken( {".to_owned()
        } else {
            format!(
                "export function f{index}(a: boolean, b: boolean) {{\n  if (a && b) return 1;\n  return {index};\n}}\n"
            )
        };
        files.push((name, body));
    }
    let borrowed: Vec<_> = files
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_str()))
        .collect();
    let dir = project(&borrowed);
    // Coverage for some files, so evidence binding runs on the workers.
    let mut covered = serde_json::Map::new();
    for (name, body) in files
        .iter()
        .step_by(3)
        .filter(|(_, body)| body.lines().count() > 1)
    {
        covered.insert(
            name.clone(),
            serde_json::json!({"sha256": hex::encode(Sha256::digest(body.as_bytes())), "lines": {"2": 1, "3": 0}}),
        );
    }
    let coverage = dir.path().join("coverage.json");
    fs::write(
        &coverage,
        serde_json::json!({"version": 1, "files": covered}).to_string(),
    )
    .unwrap();
    let coverage = coverage.to_str().unwrap();
    let broken: Vec<&str> = files
        .iter()
        .filter(|(_, body)| body.lines().count() == 1)
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(broken.len(), 5);
    for format in [
        "text",
        "json",
        "xml",
        "html",
        "sarif",
        "junit",
        "codequality",
    ] {
        // Baselines are format-independent: one format is enough for them.
        let variants: &[&str] = if format == "json" {
            &["syntax-report", "baseline"]
        } else {
            &["syntax-report"]
        };
        for &variant in variants {
            let mut outputs = Vec::new();
            for jobs in ["1", "4"] {
                let baseline = dir.path().join(format!("baseline-{jobs}.json"));
                let report = dir.path().join("report.out");
                // An existing destination, so the preflight walk runs as well.
                fs::write(&report, "previous").unwrap();
                let mut args = vec![
                    "--jobs",
                    jobs,
                    "--format",
                    format,
                    "--coverage",
                    coverage,
                    "--output",
                    report.to_str().unwrap(),
                ];
                if variant == "baseline" {
                    args.extend(["--write-baseline", baseline.to_str().unwrap()]);
                    for name in &broken {
                        args.extend(["--exclude", name]);
                    }
                } else {
                    args.extend(["--on-syntax-error", "report"]);
                }
                let out = at(dir.path(), &args);
                assert_eq!(out.status.code(), Some(1), "{out:?}");
                assert!(out.stdout.is_empty());
                let snapshot = fs::read(&baseline).unwrap_or_default();
                assert_eq!(snapshot.is_empty(), variant != "baseline");
                outputs.push((fs::read(&report).unwrap(), snapshot));
                let _ = fs::remove_file(baseline);
            }
            assert!(
                outputs.windows(2).all(|pair| pair[0] == pair[1]),
                "{format} {variant}"
            );
        }
    }
    let out = at(dir.path(), &["--jobs", "0"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty());
}

#[test]
fn empty_and_type_only_projects_succeed_with_explicit_zero_counts() {
    let dir = project(&[("types.ts", "export interface Thing { name: string }")]);
    let out = at(dir.path(), &["--format", "json"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json(&out)["files_scanned"], 1);
    assert_eq!(json(&out)["functions"], serde_json::json!([]));
    fs::remove_file(dir.path().join("types.ts")).unwrap();
    let out = at(dir.path(), &["--format", "json"]);
    assert_eq!(json(&out)["files_scanned"], 0);
}

#[test]
fn report_rejects_selected_unselected_and_ignored_source_hardlinks() {
    let source = "export function f(){return 1;}";
    let dir = project(&[
        ("selected.ts", source),
        ("hidden ü/unselected.ts", source),
        (".gitignore", "hidden ü/\n"),
    ]);
    for file in ["selected.ts", "hidden ü/unselected.ts"] {
        let output = dir.path().join("report.json");
        fs::hard_link(dir.path().join(file), &output).unwrap();
        let result = at(
            dir.path(),
            &["selected.ts", "--output", output.to_str().unwrap()],
        );
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("source file"),
            "{result:?}"
        );
        assert_eq!(fs::read_to_string(dir.path().join(file)).unwrap(), source);
        assert_eq!(fs::read_to_string(&output).unwrap(), source);
        fs::remove_file(output).unwrap();
    }
}

#[test]
fn report_rejects_typescript_destinations_even_when_missing_or_unselected() {
    let source = "export function f(){return 1;}";
    let dir = project(&[("selected.ts", source), ("unselected.ts", source)]);
    for file in [
        "unselected.ts",
        "new.tsx",
        "new.mts",
        "new.cts",
        "new.d.ts",
        "new.TS",
        ".ts",
    ] {
        let output = dir.path().join(file);
        let result = at(
            dir.path(),
            &["selected.ts", "--output", output.to_str().unwrap()],
        );
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("source destination"));
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("unselected.ts")).unwrap(),
        source
    );
    assert!(!dir.path().join("new.tsx").exists());
}

#[test]
fn report_rejects_coverage_input_and_hardlink_alias() {
    let dir = project(&[("a.ts", "export function f(){return 1;}")]);
    let coverage = dir.path().join("coverage.json");
    let original = r#"{"version":1,"files":{}}"#;
    fs::write(&coverage, original).unwrap();
    let alias = dir.path().join("alias.json");
    fs::hard_link(&coverage, &alias).unwrap();
    for output in [&coverage, &alias] {
        let result = at(
            dir.path(),
            &[
                "--coverage",
                coverage.to_str().unwrap(),
                "--output",
                output.to_str().unwrap(),
            ],
        );
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("coverage input"));
        assert_eq!(fs::read_to_string(&coverage).unwrap(), original);
    }
}

#[test]
fn atomic_report_replacement_preserves_other_links_and_cleans_temporary_files() {
    let dir = project(&[("path with ü/a.ts", "export function f(){return 1;}")]);
    let output = dir.path().join("report ü.json");
    let previous = dir.path().join("previous.json");
    fs::write(&output, "previous report").unwrap();
    fs::hard_link(&output, &previous).unwrap();
    let result = at(
        dir.path(),
        &[
            "path with ü/a.ts",
            "--format",
            "json",
            "--output",
            output.to_str().unwrap(),
        ],
    );
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
    assert_eq!(report["functions"][0]["path"], "path with ü/a.ts");
    assert_eq!(fs::read_to_string(previous).unwrap(), "previous report");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    // A failed scan must leave a previously published report byte-for-byte intact.
    let bytes = fs::read(&output).unwrap();
    fs::write(dir.path().join("broken.ts"), "function {").unwrap();
    assert_eq!(
        at(dir.path(), &["--output", output.to_str().unwrap()])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(fs::read(output).unwrap(), bytes);
}

#[cfg(unix)]
#[test]
fn report_rejects_symlinks_including_extension_changing_and_dangling_links() {
    use std::os::unix::fs::symlink;
    let dir = project(&[("a.ts", "export function f(){return 1;}")]);
    for target in ["a.ts", "missing.ts"] {
        let output = dir.path().join("alias.json");
        symlink(dir.path().join(target), &output).unwrap();
        let result = at(dir.path(), &["--output", output.to_str().unwrap()]);
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("symbolic link"));
        fs::remove_file(output).unwrap();
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("a.ts")).unwrap(),
        "export function f(){return 1;}"
    );
    assert!(!dir.path().join("missing.ts").exists());
}

#[test]
fn deeply_nested_valid_expressions_do_not_abort() {
    let dir = tempfile::tempdir().unwrap();
    for depth in [1, 64, 512, 4_096, 20_000] {
        let source = format!(
            "export function f(){{return {}1{};}}",
            "(".repeat(depth),
            ")".repeat(depth)
        );
        fs::write(dir.path().join("deep.ts"), source).unwrap();
        let result = at(dir.path(), &["--format", "json"]);
        assert_eq!(result.status.code(), Some(0), "depth {depth}: {result:?}");
        assert_eq!(json(&result)["functions"][0]["complexity"], 1);
    }
}

#[test]
fn deeply_nested_function_names_do_not_recurse() {
    let dir = tempfile::tempdir().unwrap();
    let depth = 64;
    let source = format!(
        "{}return 1;{}",
        "function f(){".repeat(depth),
        "}".repeat(depth)
    );
    fs::write(dir.path().join("deep.ts"), source).unwrap();
    let result = at(dir.path(), &["--format", "json"]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert_eq!(json(&result)["functions"].as_array().unwrap().len(), depth);
    assert_eq!(
        json(&result)["functions"][depth - 1]["name"],
        vec!["f"; depth].join("::")
    );
}

#[cfg(unix)]
#[test]
fn failed_report_write_preserves_existing_report_and_removes_staging_file() {
    let dir = tempfile::tempdir().unwrap();
    let source: String = (0..100)
        .map(|i| format!("export function f{i}(){{return 1;}}\n"))
        .collect();
    fs::write(dir.path().join("a.ts"), source).unwrap();
    let output = dir.path().join("report.json");
    fs::write(&output, "previous complete report").unwrap();
    let result = Command::new("python3")
        // The file-size limit also truncates LLVM's exit-time profile. Keep
        // this one failure-injection child out of the coverage merge inputs.
        .env("LLVM_PROFILE_FILE", "/dev/null")
        .args([
            "-c",
            r#"
import resource, signal, subprocess, sys
signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
resource.setrlimit(resource.RLIMIT_FSIZE, (1024, 1024))
sys.exit(subprocess.call(sys.argv[1:], restore_signals=False))
"#,
        ])
        .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
        .arg(env!("CARGO_BIN_EXE_ts-crap"))
        .arg("--root")
        .arg(dir.path())
        .args(["--format", "json", "--output"])
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stderr).contains("cannot write report"));
    assert_eq!(
        fs::read_to_string(output).unwrap(),
        "previous complete report"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn stdout_reports_match_output_files_whether_staged_on_disk_or_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    // An unusable temporary directory makes the CLI hold stdout in memory.
    let missing = dir.path().join("no-such-temp-dir");
    for format in [
        "text",
        "json",
        "xml",
        "html",
        "sarif",
        "junit",
        "codequality",
    ] {
        let output = dir.path().join(format!("report.{format}"));
        let written = run(&["--format", format, "--output", output.to_str().unwrap()]);
        assert_eq!(written.status.code(), Some(1), "{written:?}");
        let expected = fs::read(&output).unwrap();
        let staged = run(&["--format", format]);
        let in_memory = Command::new(env!("CARGO_BIN_EXE_ts-crap"))
            .env("TS_CRAP_FAIL_ON_VIOLATION", "1")
            .args(["--root", fixture().to_str().unwrap(), "--format", format])
            .env("TMPDIR", &missing)
            .env("TMP", &missing)
            .env("TEMP", &missing)
            .output()
            .unwrap();
        for out in [&staged, &in_memory] {
            assert_eq!(out.status.code(), Some(1), "{format}: {out:?}");
            assert!(out.stderr.is_empty(), "{format}: {out:?}");
            assert_eq!(out.stdout, expected, "{format}");
        }
    }
}

#[test]
fn written_baseline_matches_the_library_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("baseline.json");
    let out = run(&["--write-baseline", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = ts_crap::scan(&ts_crap::ScanOptions {
        root: fixture(),
        paths: Vec::new(),
        threshold: None,
        coverage: None,
        diff: None,
        pr: None,
        config: None,
        include: Vec::new(),
        exclude: Vec::new(),
        require_coverage: None,
        fail_on_empty: None,
    })
    .unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        ts_crap::baseline::Baseline::capture(&report)
            .render()
            .unwrap()
    );
}

#[test]
fn compares_and_writes_an_absolute_baseline_in_one_scan() {
    let dir = project(&[(
        "a.ts",
        "function f(a: boolean) { if (a) return 1; return 0; }",
    )]);
    let root = dir.path();
    let old = root.join("old.json");
    let new = root.join("new.json");
    let absolute = root.join("absolute.json");
    let old = old.to_str().unwrap();
    let new = new.to_str().unwrap();
    let absolute = absolute.to_str().unwrap();
    let options = ["--threshold", "1", "--format", "json"];
    let scan = |args: &[&str]| at(root, &[options.as_slice(), args].concat());
    let seed = scan(&["--write-baseline", old]);
    assert_eq!(seed.status.code(), Some(1), "{seed:?}");
    let seed_bytes = fs::read(old).unwrap();

    let compare = scan(&["--baseline", old]);
    assert_eq!(compare.status.code(), Some(0), "{compare:?}");
    let combined = scan(&["--baseline", old, "--write-baseline", new]);
    assert_eq!(
        combined.status.code(),
        compare.status.code(),
        "{combined:?}"
    );
    assert_eq!(combined.stdout, compare.stdout);
    assert_eq!(fs::read(new).unwrap(), seed_bytes);

    fs::write(
        root.join("a.ts"),
        "function f(a: boolean, b: boolean) { if (a) return 1; if (b) return 2; return 0; }",
    )
    .unwrap();
    let compare = scan(&["--baseline", old]);
    assert_eq!(compare.status.code(), Some(1), "{compare:?}");
    let combined = scan(&["--baseline", old, "--write-baseline", new]);
    assert_eq!(
        combined.status.code(),
        compare.status.code(),
        "{combined:?}"
    );
    assert_eq!(combined.stdout, compare.stdout);
    let write = scan(&["--write-baseline", absolute]);
    assert_eq!(write.status.code(), Some(1), "{write:?}");
    assert_eq!(fs::read(new).unwrap(), fs::read(absolute).unwrap());
    assert_ne!(fs::read(new).unwrap(), seed_bytes);

    let same = scan(&["--baseline", old, "--write-baseline", old]);
    assert_eq!(same.status.code(), Some(2), "{same:?}");
    assert_eq!(fs::read(old).unwrap(), seed_bytes);
}

const FORMATS: [&str; 7] = [
    "text",
    "json",
    "xml",
    "html",
    "sarif",
    "junit",
    "codequality",
];

#[test]
fn one_scan_writes_every_requested_report_byte_identical_to_separate_scans() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let mut args = vec!["--format".to_owned(), "json".to_owned()];
    for format in FORMATS {
        args.push("--report".to_owned());
        args.push(format!(
            "{format}={}",
            path(&format!("all.{format}")).display()
        ));
    }
    let combined = run(&args.iter().map(String::as_str).collect::<Vec<_>>());
    // The gate result and the primary (stdout) report are unchanged by --report.
    let alone = run(&["--format", "json"]);
    assert_eq!(combined.status.code(), Some(1), "{combined:?}");
    assert_eq!(combined.stdout, alone.stdout);
    assert!(combined.stderr.is_empty(), "{combined:?}");
    for format in FORMATS {
        let single = path(&format!("single.{format}"));
        let separate = run(&["--format", format, "--output", single.to_str().unwrap()]);
        assert_eq!(separate.status.code(), Some(1), "{format}: {separate:?}");
        assert_eq!(
            fs::read(path(&format!("all.{format}"))).unwrap(),
            fs::read(&single).unwrap(),
            "{format}"
        );
    }
}

#[test]
fn reports_are_complete_whatever_the_primary_output_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let primary = dir.path().join("top.txt");
    let json = dir.path().join("all.json");
    let sarif = dir.path().join("all.sarif");
    // --only-failing alone would reject SARIF, and --sort/--top would reject
    // JSON; neither applies to --report files.
    let out = run(&[
        "--only-failing",
        "--sort",
        "crap",
        "--top",
        "1",
        "--output",
        primary.to_str().unwrap(),
        "--report",
        &format!("json={}", json.display()),
        "--report",
        &format!("sarif={}", sarif.display()),
    ]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let full = run(&["--format", "json"]);
    assert_eq!(fs::read(&json).unwrap(), full.stdout);
    assert_eq!(
        fs::read(&sarif).unwrap(),
        run(&["--format", "sarif"]).stdout
    );
    let navigated = run(&["--only-failing", "--sort", "crap", "--top", "1"]);
    assert_eq!(fs::read(&primary).unwrap(), navigated.stdout);
    let functions = json_value(&fs::read(&json).unwrap())["functions"]
        .as_array()
        .unwrap()
        .len();
    assert!(
        functions > 1,
        "fixture must have several functions: {functions}"
    );
}

#[test]
fn reports_and_a_baseline_come_from_the_same_scan() {
    let dir = tempfile::tempdir().unwrap();
    let baseline = dir.path().join("baseline.json");
    let report = dir.path().join("report.html");
    let out = run(&[
        "--write-baseline",
        baseline.to_str().unwrap(),
        "--report",
        &format!("html={}", report.display()),
    ]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let alone = dir.path().join("alone.json");
    assert_eq!(
        run(&["--write-baseline", alone.to_str().unwrap()])
            .status
            .code(),
        Some(1)
    );
    assert_eq!(fs::read(&baseline).unwrap(), fs::read(&alone).unwrap());
    assert_eq!(
        fs::read(&report).unwrap(),
        run(&["--format", "html"]).stdout
    );
}

#[test]
fn malformed_report_targets_are_usage_errors() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let named = format!("json={}", file.display());
    for (spec, message) in [
        ("r.json", "expected FORMAT=PATH"),
        ("yaml=r.yml", "unknown report format `yaml`"),
        ("JSON=r.json", "unknown report format `JSON`"),
        ("json=", "report path must not be empty"),
    ] {
        let out = run(&["--report", spec, "--report", &named]);
        assert_eq!(out.status.code(), Some(2), "{spec}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(message),
            "{spec}: {out:?}"
        );
        assert!(out.stdout.is_empty(), "{spec}: {out:?}");
        assert!(!file.exists(), "{spec}");
    }
    // A path may itself contain `=`: only the first one separates the format.
    let odd = dir.path().join("a=b.json");
    let out = run(&["--report", &format!("json={}", odd.display())]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(fs::read(&odd).unwrap(), run(&["--format", "json"]).stdout);
}

#[test]
fn report_destinations_must_differ_and_never_overwrite_inputs() {
    let dir = project(&[("a.ts", "export function f(){return 1;}")]);
    let report = dir.path().join("report.json");
    let other = dir.path().join("other.xml");
    let coverage = dir.path().join("coverage.json");
    fs::write(&coverage, "previous coverage").unwrap();
    let report_spec = format!("json={}", report.display());
    let cases: Vec<Vec<String>> = vec![
        // Two reports, or a report and the primary output, sharing a file.
        vec![
            "--report".into(),
            report_spec.clone(),
            "--report".into(),
            format!("xml={}", report.display()),
        ],
        vec![
            "--output".into(),
            report.display().to_string(),
            "--report".into(),
            format!("xml={}", dir.path().join(".").join("report.json").display()),
        ],
        vec![
            "--write-baseline".into(),
            report.display().to_string(),
            "--report".into(),
            report_spec.clone(),
        ],
        // A report over an input or a TypeScript source.
        vec![
            "--coverage".into(),
            coverage.display().to_string(),
            "--report".into(),
            format!("json={}", coverage.display()),
            "--report".into(),
            format!("xml={}", other.display()),
        ],
        vec![
            "--report".into(),
            format!("text={}", dir.path().join("a.ts").display()),
            "--report".into(),
            format!("xml={}", other.display()),
        ],
    ];
    let reasons = [
        "must differ",
        "must differ",
        "must differ",
        "cannot overwrite",
        "cannot overwrite",
    ];
    for (args, reason) in cases.iter().zip(reasons) {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = at(dir.path(), &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{args:?}: {out:?}"
        );
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        // Nothing is published when any destination is rejected.
        assert!(!report.exists(), "{args:?}");
        assert!(!other.exists(), "{args:?}");
        assert_eq!(fs::read_to_string(&coverage).unwrap(), "previous coverage");
        assert_eq!(
            fs::read_to_string(dir.path().join("a.ts")).unwrap(),
            "export function f(){return 1;}"
        );
    }
    let out = at(dir.path(), &["--report", &report_spec]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(report.exists());
}

fn json_value(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap()
}
