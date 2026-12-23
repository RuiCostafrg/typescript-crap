# CLI reference

Run `ts-crap --help` for the full list of flags. See [the README](../README.md) for installation and a quick start.

## Usage

```sh
# Entire project, threshold defaults to 10
ts-crap --root /path/to/project

# Several files and directories, deduplicated
ts-crap --root /path/to/project src/a.ts src/b.ts src/components

# A score strictly ABOVE 20 fails; a score equal to 20 passes
ts-crap --root /path/to/project --threshold 20

# Files changed between merge-base(origin/main, HEAD) and HEAD
ts-crap --root /path/to/project --diff origin/main

# Current PR, or a specific PR (already checked out locally)
ts-crap --root /path/to/project --pr
ts-crap --root /path/to/project --pr=42
ts-crap --root /path/to/project --pr=https://github.com/owner/repo/pull/42

# Restrict diff selection further
ts-crap --root /path/to/project src --diff origin/main

# Optional machine-readable or standalone HTML reports
ts-crap --root /path/to/project --format json --output report.json
ts-crap --root /path/to/project --format xml --output report.xml
ts-crap --root /path/to/project --format html --output report.html
ts-crap --root /path/to/project --format junit --output crap-junit.xml
ts-crap --root /path/to/project --format codequality --output gl-code-quality.json

# Several reports from one scan: text on stdout, plus SARIF and HTML files
ts-crap --root /path/to/project \
  --report sarif=crap.sarif --report html=report.html
```

Positional source paths are relative to `--root` (absolute paths inside that root
also work). Coverage and output paths are relative to the **calling directory**.
Without `--output`, the selected report is written to stdout. Output parent
directories must already exist. Reports are still emitted when the quality gate
fails; input/processing errors instead produce stderr and no new report.
Do not reuse an existing report after a failed command—check its exit code.

`--report FORMAT=PATH` (repeatable) writes another report from the same scan,
in `text`, `json`, `xml`, `html`, `sarif`, `junit` or `codequality`, so a pipeline that needs several
formats parses, scores and gates the project once. Each file is identical to
`--format FORMAT --output PATH` without navigation options: `--only-failing`,
`--sort` and `--top` shape only the primary report (stdout or `--output`), and
`--report` files are always complete. Only the first `=` separates the format,
so the path may contain `=`. The gate result (exit 0 or 1) is the same with
or without `--report`; like `--output`, an invalid or unwritable destination
is an error (exit 2). See [report output safety](#report-output-safety).

### Finding and navigating failures

```sh
ts-crap --root . --only-failing --sort crap --top 20
ts-crap --root . --format html --only-failing --output report.html
ts-crap --root . --format xml --only-failing --output report.xml
ts-crap --root . --format json --only-failing --output report.json
```

Text, HTML, XML, and JSON support `--only-failing`. It includes functions flagged
by the active gate, including mutation failures when mutation evidence is
enabled. JSON keeps mutation rows aligned with the visible function rows.
Text and HTML also support descending `--sort crap` and positive `--top N`.
Filtering happens before sorting and limiting. The full selection determines
gate results, completeness counts, totals, and written baselines. SARIF
reports findings and rejects `--only-failing`, `--top`, and `--sort crap`, and
so do JUnit and Code Quality (`--sort path`, the default, is accepted by all three).

Standalone HTML includes a path/function search and an “Only failing” checkbox.
Search is literal and case-insensitive; both controls combine. All rows remain
readable with JavaScript disabled. Syntax errors include a one-based line and
UTF-8 byte column plus a bounded source-line snippet, with terminal controls
escaped in CLI diagnostics.

### Exit codes

- **0:** the scan completed and either passed the gate or ran in advisory mode.
- **1:** the gate failed with `--fail-on-violation` enabled.
- **2:** invalid arguments, invalid TypeScript, missing/stale inputs or coverage,
  Git/gh errors, or report I/O errors.

A direct scan is advisory by default. To enforce the gate in CI, run
`ts-crap --fail-on-violation` or set `TS_CRAP_FAIL_ON_VIOLATION=1`.
GitHub Action scans and the coverage helper's `--scan` mode enforce the gate.
When upgrading an older direct CI invocation, add the flag or set the variable.
Reports still show the same quality result in both modes.

By default a selected file that does not parse aborts the whole scan (exit 2).
`--on-syntax-error report` (ts-crap 2.4.0 or later) scores every other file
instead and lists each unparsable file at its first syntax error. It appears as
`syntax_errors` in JSON, a `Syntax errors` section in text and HTML, a
`<syntax-error>` element in XML, and a located `TSCRAP002` result in SARIF. Any
unparsable file fails the completeness gate whatever the coverage
policy, and `--write-baseline` is refused until every selected file parses.
Reports for scans without syntax errors are byte-identical in both modes.

The default text report explicitly identifies empty selections. JSON/XML/HTML
include file/function counts or records, so an empty result is distinguishable
from a nonempty passing scan. Thresholds must be finite and nonnegative.

### File and diff selection

- Parses `.ts`, `.tsx`, `.mts`, and `.cts` using Tree-sitter—not regular
  expressions. Excludes `.d.ts`, `.d.mts`, and `.d.cts`.
- Directory scans honor `.gitignore`/`.ignore`, skip hidden entries and symbolic
  links, and skip directories named `node_modules`, `.git`, `target`, `dist`,
  `build` or `coverage` at any depth. `excluded_directories` in `ts-crap.json`
  replaces that list, for example to scan a real `src/build/` directory.
  An explicitly named supported source file bypasses ignore rules but cannot
  bypass the excluded directories. Missing explicit files are errors.
- Diff/PR mode takes tracked changes directly from Git, so tracked ignored/hidden
  files cannot silently disappear from the gate (generated-directory exclusions
  still apply).
- Diff mode scores **all functions in changed files**, not only changed functions
  or changed lines. Added, modified, copied, renamed, and type-changed sources are
  included; committed deletions are not scored. No changes is a successful empty scan.
- Diff mode is **committed changes only**. Selected files must match HEAD:
  uncommitted selected-file edits or missing changed files are errors. Unrelated
  untracked files are not part of a diff scan. Use ordinary file/project mode to
  scan work-in-progress code.
  Git selection ignores `diff.relative`; committed object IDs pin the source
  comparison independently of `assume-unchanged` and `skip-worktree` flags.
  CRLF/LF differences are allowed; all other bytes must match the HEAD blob,
  including when clean/smudge filters would hide a difference from `git diff`.
  Parsing and coverage hashes use the actual worktree bytes. Verification does
  not run filters or modify index flags, and uses one Git batch process per scan.
- PR mode obtains base/head OIDs with `gh pr view`, verifies local HEAD is the
  PR head, then uses the same merge-base selection. Both objects must be locally
  available: fetch/checkout the PR yourself. The tool never fetches, changes
  branches, creates a PR, or uploads reports.
- `--diff` and `--pr` are mutually exclusive. A shallow checkout missing a base
  commit is an error; fetch sufficient history (e.g. `fetch-depth: 0` in CI).
- Selections of 32 files or more are parsed and scored on up to `--jobs N`
  worker threads (default: the available cores, at most 4). Files are still read
  and verified against Git in order on one thread. Reports, baselines, exit
  codes and the reported error (always the first failing file in path order) do
  not depend on `N`. `--jobs 1` analyzes on one thread.

### Report output safety

`--output` and `--report` paths are relative to the caller's current directory.
Reports are written to a securely created sibling temporary file, synced, then
atomically replaced at the destination. A failed write preserves the previous
report. Every report and baseline destination must be a different file (paths
that differ only by letter case count as the same file), and all destinations
are checked before any is written. Each replacement is atomic, but the group is
not: if a later rename fails, earlier destinations already hold this run's
reports, and the command exits 2.
TypeScript destinations (`.ts`, `.tsx`, `.mts`, `.cts`, including declarations
and case variants), symbolic links, directories, coverage-input aliases, and
hardlinks to TypeScript files anywhere under the project root are rejected.
The alias check includes hidden, ignored and unselected sources; directory
symlinks are not followed. Concurrent project mutation is not supported.

Analysis uses iterative tree traversal so deeply nested valid expressions do
not consume the application's call stack.

## Scoring contract

```text
CRAP = CC² × (1 − coverage)³ + CC
```

Coverage is a fraction in `[0, 1]`. **Missing coverage is 0%, never 100%.**
For example, complexity 4 scores **20** uncovered, **6** at 50% coverage,
and **4** fully covered. Decisions about failure use the unrounded score.

Each implemented function starts at complexity **1**. Add one for each:

- `if` (including each `else if`), `for`/`for…in`/`for…of`, `while`, `do…while`;
- `catch`, non-default `case`, and ternary expression;
- short-circuit `&&`, `||`, `??`, `&&=`, `||=`, `??=`.

Plain `else`, `default`, `try`, `finally`, optional chaining and type-only syntax
do not add complexity in this tool's convention. Comments and strings never count.

Includes declarations/expressions, arrows, generators, constructors, getters,
setters, class/object methods, and implemented overloads. Declaration-only
signatures are not scored. Nested functions are separate records and their
decisions are excluded from the enclosing function. Names are inferred where
possible; anonymous callbacks use `<anonymous@line:column>`. Class and nested
function names carry scope qualifiers; locations disambiguate duplicate names.
Columns are one-based **UTF-8 byte columns**, matching Tree-sitter.

Coverage is measured over the unique **executable statement-start lines owned by
the function**, excluding nested function bodies. Default parameter/destructuring
initializers also own their expression's starting line. Expression-bodied arrows use
their expression's starting line. Missing hits are uncovered, and empty functions
conservatively get 0% coverage. This is a documented line-based approximation:
multiple statements/functions on one line share line evidence, so prefer normal
multiline formatting. It is not branch or function-invocation coverage.

## Native coverage schema (v1)

```json
{
  "version": 1,
  "files": {
    "src/example.ts": {
      "sha256": "<64 hex characters: SHA-256 of the exact source bytes>",
      "lines": { "2": 1, "3": 0, "4": 3 }
    }
  }
}
```

Paths must be normalized root-relative slash paths. Source paths containing literal
backslashes or colons cannot be represented by schema v1 and are rejected by the
scanner and collectors; actual Windows directory separators are encoded as `/`.
Line keys are canonical,
positive one-based decimal integers; hits are nonnegative integers. Duplicate file
paths or line keys are errors, including equivalent JSON-escaped keys. Unknown
fields, invalid hashes/versions/counts, out-of-range lines in selected sources, and
selected source/hash mismatches are errors. Missing files/line hits mean 0% coverage.
Unselected coverage entries may refer to files outside the scan; their source
hashes are not validated because those files are not analyzed. Hashes ensure
freshness, not trust: use coverage generated by your own test pipeline.

## Project configuration

`ts-crap.json` in the project root configures selection and gate policy. Unknown
fields and unknown versions are errors. Globs use forward slashes relative to
`--root`; `*` stops at directory boundaries and `**` matches
across directories. Includes default to all supported sources and excludes default
to empty. Built-in generated/dependency exclusions and ignore rules still apply.
Explicit paths and Git selection intersect these rules. Excludes always win.
`--config FILE` selects a config relative to the caller; repeated `--include` or
`--exclude` flags replace the corresponding configured list. No environment or
ancestor config is loaded, so results do not depend on the caller's directory.

```json
{
  "version": 1,
  "include": ["packages/**/src/**/*.ts", "packages/**/src/**/*.tsx"],
  "exclude": ["**/*.test.ts", "**/*.test.tsx"],
  "threshold": 10,
  "require_coverage": true,
  "fail_on_empty": true
}
```

For completion and validation in your editor, add a `$schema` key (ts-crap 4.2.0
or later). The scanner ignores its value and never fetches it. Older scanners
reject the key as unknown.

```json
{
  "$schema": "https://raw.githubusercontent.com/RuiCostafrg/typescript-crap/main/schemas/config-v1.schema.json",
  "version": 1
}
```

### Ignore tests, mocks and generated files

Tests, mocks and generated sources are scored unless you exclude them. This
configuration leaves out the common naming conventions; keep the lines that match
your project:

<!-- recipe: ignore-non-sources -->
```json
{
  "version": 1,
  "exclude": [
    "**/*.{test,tests,spec,specs,mock,mocks,fixture,fixtures}.{ts,tsx,mts,cts}",
    "**/{__tests__,__mocks__,__fixtures__,test,tests,spec,specs,mocks,fixtures}/**",
    "**/*.config.{ts,mts,cts}",
    "**/*.{gen,generated}.{ts,tsx,mts,cts}",
    "**/{__generated__,generated}/**"
  ]
}
```

Excluded files are not scored in any mode, including `--diff`, `--pr` and
explicitly named paths, so check that no hand-written source matches. `--exclude`
on the command line replaces this list instead of adding to it.

### Excluded directories

`excluded_directories` (ts-crap 2.4.0 or later) replaces the built-in excluded
directory names. Each entry is one non-empty directory name, matched at any depth. Path
separators (`/`, `\`), NUL characters, `.`, `..` and duplicates are invalid;
`[]` excludes nothing. Omitting it keeps the
defaults `["node_modules", ".git", "target", "dist", "build", "coverage"]`. Keep
`node_modules` and `.git` when you replace the list. The coverage helpers read
this key from the same file (`ROOT/ts-crap.json` or `--config`), so they skip
the same directory names as the scanner. They do not apply `.gitignore` or skip
hidden entries, so they may record extra files the scanner never selects; those
records are unused. Older scanners reject the key as unknown.

```json
{
  "version": 1,
  "include": ["src/**"],
  "excluded_directories": ["node_modules", ".git", "target", "dist", "coverage"]
}
```

Gate settings resolve independently: an explicit CLI value overrides the project
config, which overrides the built-in defaults (`threshold: 10`,
`require_coverage: false`, `fail_on_empty: false`). A threshold must be finite and
nonnegative; zero is valid. Boolean settings must be JSON booleans. Nulls,
duplicate fields, and invalid gate settings are errors even when overridden by
the CLI. Existing selection-only configs keep their previous behavior.

Bare boolean flags enable their gates. Use `=false` to disable a configured gate,
or `=true` to enable it explicitly. Boolean values require `=` so a following path
is never consumed as a value:

```sh
ts-crap --coverage imported-coverage.json
ts-crap --threshold 20 --require-coverage=false --fail-on-empty=false
```

The resolved threshold appears in reports and baselines. Baseline comparison
still requires matching thresholds, and a baseline cannot suppress a configured
completeness failure. In the Rust API, `ScanOptions.threshold`,
`require_coverage`, and `fail_on_empty` are `Option` overrides: `None` inherits
policy; `Some(value)` explicitly overrides it, including `Some(false)`.

To apply different limits to different parts of a project, run a gate for each
scope. Keep the include patterns disjoint and give each scope its own reviewed
baseline if it uses regression checking:

```sh
ts-crap --fail-on-violation --include 'packages/new/**' --threshold 8 --baseline new-baseline.json
ts-crap --fail-on-violation --include 'packages/legacy/**' --threshold 20 --baseline legacy-baseline.json
```

Create each snapshot with the same include pattern and threshold that its gate
will use. Give each gate its own CI job so both scopes report even if one
fails.

`--require-coverage` fails when any selected file has no coverage entry or any
function-owned statement start has no line entry. A recorded zero is evidence of
an uncovered line; it still affects CRAP normally. Reports count files and
functions missing evidence. `--fail-on-empty` fails selections with no implemented
functions. Both are opt-in through config or flags; empty diffs keep passing by
default. Completeness failures remain failures when using a regression baseline.

### Regression baselines

```sh
ts-crap --root . --write-baseline crap-baseline.json # absolute gate exit still applies
ts-crap --root . --baseline crap-baseline.json
ts-crap --root . --baseline crap-baseline.json --write-baseline candidate-baseline.json
# A function edited while moving files needs an explicit mapping:
ts-crap --baseline crap-baseline.json --baseline-rename src/old.ts=src/new.ts
```

Review and commit the version-1 baseline. It stores absolute scores, threshold,
paths, qualified names and SHA256 token identities, without source text. Valid
hexadecimal identities are normalized to lowercase when loaded, so letter case
does not affect matching. The threshold must match. Only scores strictly above
the threshold and strictly above the matched baseline score fail. New violations
fail; removed/improved violations pass. Absolute gates remain the default. Baseline creation never changes gate
exit codes. When both flags are supplied, the report and exit status reflect
the comparison, and the new file stores the current absolute scores. Use a
different path for the new snapshot so the reviewed input stays intact.

A unique path plus qualified function name matches edits. Token fingerprints
ignore comments, formatting and separately scored descendant functions and match unique unchanged functions across file
moves, including anonymous functions whose locations shifted. Renamed functions,
including inferred variable/property/field names,
are new identities; edited moves require the explicit mapping above. Ambiguous
matches fail conservatively as new violations. Duplicate names should be given
unique scopes before relying on name-based matching. Prefer full-project baselines;
a diff-generated baseline only records the selected functions. Baselines are
reviewed policy inputs, not authenticated proof of past code quality.

## SARIF

`--format sarif --output crap.sarif` emits SARIF 2.1.0 with stable `TSCRAP001`
(score), `TSCRAP002` (completeness), and — with `--mutation-report` —
`TSCRAP003` (surviving or uncovered mutants) rule IDs, relative
percent-encoded URIs and function fingerprints. Upload it with your
repository's SARIF integration; output does not change gate exit codes. Every result has a
location, which GitHub code scanning requires. The completeness result covers the
whole selection, so it points at the first file missing coverage or not parsed, or
at `ts-crap.json` when nothing was selected. Text
and error diagnostics escape controls and bidirectional formatting
characters; JSON retains raw values for machine readers.

## JUnit XML

`--format junit --output crap-junit.xml` (or `--report junit=crap-junit.xml`)
writes the complete report as JUnit XML for CI test-report views such as
GitLab's `artifacts:reports:junit`, Jenkins, Azure Pipelines and the JUnit
reporter actions. One `ts-crap` test suite holds a test case for each selected
function (class name: its path; name: `function (line:column)`), one named
`parse` for each file not scored under `--on-syntax-error report`, and a
`coverage completeness` case. A test case fails exactly where SARIF reports a
result, with the same `TSCRAP001`, `TSCRAP002` or `TSCRAP003` rule ID as the
failure type. A function a baseline accepts passes unless mutation evidence
fails it, since baselines never suppress the mutation gate (`TSCRAP003`). Suite properties record
the threshold, files scanned and gate result. The format does not change gate
exit codes. A primary JUnit report rejects `--only-failing`, `--sort crap` and
`--top`; a `--report junit=PATH` file ignores them and is always complete. Library callers
use `ts_crap::render_junit_to`.

```yaml
# GitLab CI: the gate fails the job, and the report is uploaded either way.
crap:
  script:
    - ts-crap --root . --coverage coverage.json --fail-on-violation
      --report junit=crap-junit.xml
  artifacts:
    when: always
    reports:
      junit: crap-junit.xml
```

## GitLab Code Quality

`--format codequality --output gl-code-quality.json` (or
`--report codequality=gl-code-quality.json`) writes the complete report as a
[GitLab Code Quality](https://docs.gitlab.com/ci/testing/code_quality/) JSON
array, so merge requests show new and resolved CRAP findings in the widget and
the diff. Each failing function is one `major` issue with check name
`TSCRAP001` (category `Complexity`) or, when mutation evidence fails it,
`TSCRAP003` (category `Bug Risk`), spanning the function's lines. Each file not
scored under `--on-syntax-error report` is a `critical` `TSCRAP002` issue. The
completeness gate has no file to point to, so it is not an issue: the exit
status and the other formats still report it. A function a baseline accepts is
not an issue unless mutation evidence fails it.

Fingerprints are SHA-256 digests of the path and the function's qualified name
(such as `Parser::parse`), not its line or body, so GitLab keeps tracking a
finding when the function moves or is edited; a rename starts a new finding.
Anonymous functions, whose names embed their position, use their token
identity instead. Repeats of a key in one file get an ordinal in source order,
counted over every function so a sibling passing or failing never shifts it. Paths are
relative to `--root`, and GitLab resolves them against the repository, so run
the scan with `--root` at the repository root. The format does not change gate
exit codes. A primary Code Quality report rejects `--only-failing`, `--sort
crap` and `--top`; a `--report codequality=PATH` file ignores them and is always
complete. Library callers use `ts_crap::render_code_quality_to`.

```yaml
# GitLab CI: JUnit for the test view, Code Quality for the merge request widget.
crap:
  script:
    - ts-crap --root . --coverage coverage.json --fail-on-violation
      --report junit=crap-junit.xml --report codequality=gl-code-quality.json
  artifacts:
    when: always
    reports:
      junit: crap-junit.xml
      codequality: gl-code-quality.json
```
