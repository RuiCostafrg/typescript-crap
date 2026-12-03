# Migrating to ts-crap 4.0

ts-crap 4.0 changes one thing: the exit status of a direct CLI scan whose
quality gate fails. Scoring, configuration, schemas, baselines, unfiltered
report output, the Rust library API, and the GitHub Action are unchanged.

## What changed

| A valid scan fails the gate | 3.x | 4.0 |
| --- | --- | --- |
| `ts-crap …` | exit **1** | exit **0** (advisory) |
| `ts-crap --fail-on-violation …` | not accepted (exit 2) | exit **1** |
| `TS_CRAP_FAIL_ON_VIOLATION=1 ts-crap …` | exit **1** (variable ignored) | exit **1** |

A passing scan still exits 0, and invalid input or scan errors still exit 2.
The report is the same in both modes; only the exit status differs.

## Who needs to change something

**Direct CLI calls in CI.** If a job runs `ts-crap` (or `npx ts-crap`) and relies on
its exit status to fail the build, it passes silently after the upgrade unless
you opt in. Use either form:

```sh
ts-crap --root . --coverage coverage.json --require-coverage --fail-on-violation
```

```sh
export TS_CRAP_FAIL_ON_VIOLATION=1   # only the exact value 1 enables enforcement
ts-crap --root . --coverage coverage.json --require-coverage
```

The environment variable is the safer choice while a pipeline might still
install a 3.x scanner: 3.x ignores the variable and already enforces the gate,
while 3.x rejects the unknown `--fail-on-violation` flag with exit 2.

**No change needed** for:

- The GitHub Action with `scan: true`. It sets `TS_CRAP_FAIL_ON_VIOLATION=1`,
  so it enforces the gate with 4.0 and with every older `version:` it accepts
  (2.2.1 or newer).
- The coverage helper's `--scan` mode, which also enforces the gate. The command
  it prints without `--scan` is a direct scan: add `--fail-on-violation` if you
  run it yourself in CI.
- Rust library users. `scan` and `scan_with` return the same reports; the exit
  decision lives in the CLI.
- Local and exploratory runs that only read the report.

## New in 4.0

- `--only-failing` now also filters function rows in JSON and XML. Summaries
  still describe the full selection, so totals and the gate result are
  unchanged. SARIF rejects the option.
- `--baseline` and `--write-baseline` can be combined in one scan: the exit
  status and report reflect the comparison, and the new file stores the current
  absolute scores.

## Checking an upgraded pipeline

Add `--threshold 0` to your existing CI scan command, keeping whatever
enforcement it already uses (`--fail-on-violation` or
`TS_CRAP_FAIL_ON_VIOLATION=1`). Every function scores above 0, so run the job
once and confirm that it fails. If it passes, the job is still advisory. Then
remove `--threshold 0`.

For example, if the CI step runs:

```sh
ts-crap --root . --coverage coverage.json --require-coverage --fail-on-violation
```

run this once and expect the step to fail with exit 1:

```sh
ts-crap --root . --coverage coverage.json --require-coverage --fail-on-violation --threshold 0
```
