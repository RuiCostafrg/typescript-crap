# The 4.x compatibility contract

This contract applies starting with ts-crap 4.0.0. It continues the 3.x
contract except for the direct CLI's exit status on a failed gate, which is
now opt-in (see [the 4.0 migration guide](MIGRATING_TO_V4.md)). The Rust library
API, helpers, schemas, and unfiltered serialized documents are unchanged. The CLI, helper bundle, and
schemas are versioned together. Install helpers from the exact same release as
the scanner. Native coverage, configuration, baseline, and JSON report documents currently use independent integer schema version **1**.

## Scoring and selection

The normative scoring rules are the [scoring contract](CLI.md#scoring-contract)
and executable tests in `tests/core.rs`, `tests/cli.rs`, and `tests/adoption.rs`.
CRAP is `CC² * (1 - coverage)³ + CC`, with coverage in [0, 1]. The gate uses the
unrounded score and fails strictly above the effective threshold. Missing
coverage is zero; recorded zero hits are evidence of an uncovered line, not
missing evidence. Completeness and empty-selection gates remain independent of
score and baseline suppression.

Each implemented function starts at CC 1; decisions include the documented loops,
conditionals, catches, non-default cases, ternaries, and short-circuit operators.
Nested functions own their decisions and statement starts separately. Type-only
syntax, optional chaining, plain else/default/try/finally, comments, and strings
do not add decisions. Coverage uses owned executable statement-start lines,
including default initializers. Shared-line evidence is a conservative
approximation, not branch coverage. Line and column values are one based; JSON
`column` counts UTF-8 bytes and `column_utf16` counts UTF-16 code units.

Changing these conventions, owned-token fingerprints, or existing input-path
identity rules requires a **major application release** and a documented
migration. Corrections to inputs previously rejected or unsupported may be minor;
a patch must not silently change a supported input's gate outcome. Parser or
mapping fixes that change existing scores require explicit release notes and the
same compatibility review as other scoring changes. Do not relabel a scoring
change as a routine dependency update.

Configuration discovery stays at `ROOT/ts-crap.json`, unless `--config` explicitly
selects a caller-relative file. No environment or ancestor policy is loaded.
A default config entry that is a dangling symlink is an error; only an absent
entry uses built-in defaults. Working config symlinks remain supported.
Each explicit gate override wins over config and then built-in defaults
(threshold 10; require_coverage/fail_on_empty false). Bare boolean flags mean true;
`=false` explicitly disables a configured gate. Include/exclude replacement and
exclusion precedence are documented in the [CLI reference](CLI.md#project-configuration).

LCOV helpers aggregate captures by testcase and source before source mapping,
retain conservative overlap within each testcase, then add independent testcase
line counts. A missing or empty `TN:` names the unnamed testcase for that source
record; it never inherits the preceding record's name. See the
[v2 migration guide](MIGRATING_TO_V2.md) for the change from v1 behavior. Native
version-1 coverage JSON retains its existing meaning; recollect rather than
relabeling old imported evidence.

## Process and output behavior

Direct CLI scans are advisory by default (since 4.0.0). Enforcement is enabled
by `--fail-on-violation` or by `TS_CRAP_FAIL_ON_VIOLATION` set to exactly `1`;
there is no configuration-file key. The Action and the coverage helper’s
`--scan` mode always enforce the gate. Unfiltered report formats keep their
existing contracts, and the report is the same in both modes.

- Exit **0**: a valid scan passed its effective gate, or failed it without
  enforcement enabled; help/version also exit 0.
- Exit **1**: with enforcement enabled, a valid scan failed the score,
  regression, completeness, empty, or mutation gate.
- Exit **2**: arguments, configuration, source, coverage, Git identity, or output
  publication failed. A collection helper also fails when its trusted child fails.
  Native collector child-exit propagation is documented separately in its guide.
- `--sort crap` and `--top` apply only to text and HTML; other formats reject them
  (the default `--sort path` is accepted everywhere). Since 4.0.0,
  `--only-failing` filters function rows in JSON and XML while preserving their
  report-level summaries; SARIF rejects it. Reports are produced on valid gate
  failures. Input errors do not
  replace existing reports or baselines with a partial result.
- `--on-syntax-error report` (2.4.0) is opt-in; the default `fail` keeps the
  exit-2 abort and message. Report mode adds the JSON `syntax_errors` array (only
  when nonempty), XML `<syntax-error>` elements, and located SARIF `TSCRAP002`
  results; each unparsable file fails the completeness gate. In Rust, `scan_with`
  with the `#[non_exhaustive]` `ScanExtensions` and `OnSyntaxError` types carries
  the option, so `ScanOptions` keeps its fields and `scan` is unchanged.
- `--report FORMAT=PATH` (added in 4.1.0) writes additional reports from the
  same scan. Each is byte-identical to `--format FORMAT --output PATH` without
  navigation options, and the gate result (exit 0 or 1) does not depend on it;
  an invalid or unwritable destination exits 2, as with `--output`.
- `--format junit` and `--report junit=PATH` (added in 4.1.0) write JUnit
  XML, rendered by the new `ts_crap::render_junit_to`. JUnit is a CLI format
  name only: the library's `Format` enum keeps its five variants. Like SARIF,
  a primary JUnit report rejects `--only-failing`, `--sort crap` and `--top`
  (exit 2), while `--report junit=PATH` files ignore them and stay complete.
- `--format codequality` and `--report codequality=PATH` (added in 4.1.0)
  write GitLab Code Quality JSON, rendered by the new
  `ts_crap::render_code_quality_to`. Like JUnit it is a CLI format name only,
  with the same navigation rules. Check names (`TSCRAP001` to `TSCRAP003`) and
  the fingerprint recipe are stable within a major version, so GitLab's merge
  request comparison does not churn across minor releases. A function issue's
  fingerprint is the SHA-256 of its path and qualified name (token identity for
  anonymous functions); an unparsable file's (`TSCRAP002`) is the SHA-256 of
  its path. Repeats of a key in one file add an ordinal in source order that
  counts every function, passing or failing.
- `--jobs N` (added after 2.4.0) sets the analysis worker count. The CLI defaults to the
  available cores, at most 4; the library field `ScanExtensions::jobs` defaults
  to 1, so `scan` and `scan_with` start no threads unless asked. Output and the
  reported error are the same for every value.
- Existing JSON fields retain names, types, units, and meaning. Minor releases may
  add output fields; consumers must ignore unknown output fields. Whitespace,
  object-key order, human tables/HTML markup, exact diagnostics, and displayed
  decimal precision are not APIs. Ordering of functions stays path/line/column.
- SARIF stays 2.1.0 with `TSCRAP001` score and `TSCRAP002` completeness rules,
  UTF-16 locations, relative percent-encoded URIs, and `function/v1` fingerprints.
  Optional SARIF properties may be added without changing these meanings.

## Input documents and migration

See [upgrading to 4.0](MIGRATING_TO_V4.md) for the current (CLI exit status)
migration, [upgrading to 3.0](MIGRATING_TO_V3.md) for the Rust API change,
[upgrading from v1](MIGRATING_TO_V2.md) for the 2.0 behavior changes, or
[upgrading from v0.4.0](MIGRATING_TO_V1.md) for the earlier CLI/Rust migration.

[Versioned JSON Schemas](../schemas/README.md) cover config, native coverage,
baselines, and reports. Input objects reject unknown/duplicate fields and
unsupported versions. Schema validation is structural: duplicate decoded JSON
keys, finite runtime numeric bounds, glob syntax, current-source SHA-256 checks,
source line bounds, and baseline/report cross-field invariants also require the
CLI/helper runtime. Never treat a schema pass as proof of source freshness.

Source identities are normalized root-relative forward-slash paths with no empty,
`.`/`..`, backslash, or colon components. Coverage hashes bind the exact bytes
collected before tests; source changes require recollection. Fingerprints bind
owned tokens, excluding trivia and nested function bodies. Ambiguous baseline
matches stay new findings. Renames follow the documented unique-identity and
explicit OLD=NEW rules; threshold mismatches are errors.

Config v1 gained the optional `excluded_directories` key in 2.4.0. Omitting it
keeps the built-in list, so existing configs are unchanged. A config that uses it
needs ts-crap 2.4.0 or later, because older readers reject unknown fields.

Breaking an input document's meaning requires a new document version, an explicit
reader or conversion path, and migration instructions. A new application major
may keep a document version only if its interpretation is unchanged. A scoring or
fingerprint change requires reviewing and recreating baselines with the new CLI;
never transform old scores into new evidence or silently bless an updated baseline.
Keep the previous baseline in version control for review. Coverage documents must
always be recollected against unchanged source with matching-version helpers.

## Supported test frameworks

The coverage helpers support these Vitest and Jest majors with TypeScript and
TSX sources. Each runs from its own lockfile in
[`tests/fixtures/framework-versions`](../tests/fixtures/framework-versions),
with Node 24 and 26, in the owner-gated `framework-versions` CI job: on Linux and
Windows for every pull request, and on macOS every week. Each run imports JSON and
LCOV coverage, gates it, and checks stale-source and failed-test rejection.

| Framework | Tested version | Providers | Transformer |
| --- | --- | --- | --- |
| Vitest 3 | 3.2.7 | `istanbul`, `v8` | built-in (esbuild) |
| Vitest 4 | 4.1.12 | `istanbul`, `v8` | built-in |
| Vitest 5 | 5.1.2 | `istanbul`, `v8` | built-in |
| Jest 29 | 29.7.0 | `babel` | `babel-jest` 29.7.0 |
| Jest 30 | 30.5.2 | `babel`, `v8` | `babel-jest` 30.5.2, `ts-jest` 29.4.16, `@swc/jest` 0.2.39 |

Every Jest 30 transformer and provider pair must give the scanner exactly the
`babel-jest`/`babel` results for full and partial runs. Configuration snippets
are in [FRAMEWORK_COVERAGE.md](FRAMEWORK_COVERAGE.md#jest-transformers-and-coverage-providers).
Other versions in these majors are expected to work but are not tested. A
failing matrix entry names its framework and exact version. Coverage results
are compared within a release, not across framework versions.

The 2.4.0 coverage importer additionally accepts repeated `--input` flags or a
fresh directory of raw reports. One-file invocations using regular report files
and the native coverage schema remain supported. This tightens prior behavior:
explicit symlink report inputs created during collection were previously followed
by `readFile`; 2.4.0 rejects them instead. Each input's line reduction remains
conservative before independent report counts add; the command must collect all inputs after the
source snapshot. Symbolic links and duplicate report identities are rejected.
Report files must expose stable, nonzero filesystem identities for checked
descriptor reads.

## Rust API and dependencies

The public Rust API follows SemVer starting with 1.0.0. Removing/renaming public
items, changing public struct fields or signatures, or adding variants to an
exhaustively matchable public enum requires a major release. Nonbreaking new
functions may be minor. In 3.0, `FunctionScore::identity` became
`FunctionIdentity` and `FunctionScore::path` became `Arc<str>`; see
[the 3.0 migration guide](MIGRATING_TO_V3.md). `ScanOptions` gate fields use
`Option`: None inherits
policy; Some(value), including Some(false), explicitly overrides it. The resolved
`Report.threshold` remains a scalar. The minimum supported Rust version is 1.90;
raising it requires a documented minor release and CI verification.

Internal modules, dependency types not exposed through the public API, private
layout, implementation algorithms, and performance timing are not stable APIs.
The CLI and collectors run local Git or test commands with the caller's
permissions. Provide isolation and resource budgets at the calling boundary.
See the [trusted-local execution decision](adr/0003-trusted-local-execution.md).

## Release acceptance

A version is releasable only after the exact source commit passes main CI,
coverage and mutation floors, advisory checks, installation/adoption/contract
validation, and candidate archive/helper/installer verification. Publish through
the protected release workflow; live Homebrew synchronization and a clean
published-tool CI-guide run supply publication evidence. Do not claim release
acceptance from a branch's local tests alone or bypass failed quality checks.

## Opt-in Oximut mutation evidence (2.6.0)

`--mutation-report` and `ScanExtensions::mutation_report` add evidence without
changing the CRAP formula, coverage, or threshold. The JSON version-1 report
omits `mutation` unless requested; when present it records per-function counts,
mutator scope, run completeness, and the pinned source binding. A surviving or
uncovered mutant fails an independent gate even below the CRAP threshold.
`functions[].failed` and report `failed` include this gate; CRAP baselines cannot
suppress it. Invalid or mismatched evidence exits 2; a valid gate failure exits
1 when enforcement is enabled (see [process and output behavior](#process-and-output-behavior))
and 0 otherwise. Without `--mutation-report`, output and exit behavior are unchanged. SARIF adds `TSCRAP003`
only with mutation evidence; CRAP-only findings retain `TSCRAP001`.

This reader targets Oximut 1.0.0-rc.1's observed mutant-ID derivation because its
schema-1 report has no source hashes. IDs bind whole source bytes for files
with mutants; different derivations are rejected. Files with no mutants have
no mutation evidence or freshness binding. Diagnostic mutator-family labels
are observational; subset/unknown scope cannot establish complete adequacy.
See [the design note](MUTATION_EVIDENCE.md) for limitations and upstream needs.
