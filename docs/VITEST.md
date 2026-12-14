# Vitest quickstart

Score your TypeScript functions by CRAP (complexity and coverage) using the
coverage Vitest already produces. Tested with Vitest 3, 4 and 5 and both coverage
providers on Linux, macOS and Windows (see the
[supported versions](COMPATIBILITY.md#supported-test-frameworks)).

## 1. Install

```sh
npm install --save-dev --save-exact typescript-crap @vitest/coverage-v8@VITEST_VERSION
```

Replace `VITEST_VERSION` with your installed Vitest version (`npx vitest --version`):
the coverage provider must match it exactly, as in the tested fixtures.

`typescript-crap` installs the `ts-crap` scanner and the coverage helpers at the
same version. The helpers need Node.js 24 or later. Install
`@vitest/coverage-istanbul` instead of (or as well as) `@vitest/coverage-v8` if
you prefer the Istanbul provider. Without npm, download the scanner and the
`ts-crap-coverage-helpers.zip` bundle from the
[same release](COVERAGE_HELPERS.md#install-and-compatibility) and replace
`npx typescript-crap coverage` below with `node /path/to/ts-crap-coverage-helpers/coverage-run.mjs`.
With `--scan`, put the downloaded `ts-crap` on `PATH` or pass `--scanner /path/to/ts-crap`.

## 2. Configure

Tell Vitest which sources to measure, so files that no test imports still get
(zero-hit) coverage records:

```ts
// vitest.config.ts
import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    coverage: { include: ['src/**/*.{ts,tsx}'] },
  },
});
```

Tell `ts-crap` which files to score. Without `include`, the scan also selects
test and config files, which have no coverage and fail `--require-coverage`:

```json
{
  "version": 1,
  "include": ["src/**"],
  "exclude": ["**/*.test.ts", "**/*.test.tsx"],
  "threshold": 30,
  "require_coverage": true
}
```

Save it as `ts-crap.json` in the project root. If `src` also holds mocks or
generated files, see
[how to ignore them](CLI.md#ignore-tests-mocks-and-generated-files).

## 3. Run

```sh
npx typescript-crap coverage --framework vitest --scan
```

This runs `vitest run` with coverage enabled, the JSON reporter and a fresh
private reports directory. It then converts the report into source-hashed native
coverage and runs `ts-crap --coverage … --require-coverage`. The exit status is the
scanner's: 0 pass, 1 quality gate failed, 2 error. Without `--scan` it prints the
scanner command instead.

- `--provider v8` or `--provider istanbul` picks the provider. Without it, the
  only installed provider is used, or your configured one if both are installed.
- Arguments after `--` go to Vitest, for example `-- --config vitest.ci.ts`.
  Arguments that would change the coverage reporter, directory or provider are
  rejected.
- Failing tests publish no coverage. Source edited during the run is rejected.

## JSON or LCOV

Use the default `--format json` (Istanbul JSON). It carries statement and
default-argument evidence, so functions with destructured defaults are complete.
`--format lcov` also works, but LCOV can omit default-argument declaration lines,
and those functions then count as missing coverage. See
[FRAMEWORK_COVERAGE.md](FRAMEWORK_COVERAGE.md) for the tested details.

## package.json scripts

```json
{
  "scripts": {
    "test": "vitest run",
    "crap": "typescript-crap coverage --framework vitest --scan"
  }
}
```

Run `npm run crap` locally and in CI. To keep the native report, pass
`--output coverage/ts-crap.json` (it must not exist yet), then scan it separately,
for example with `--format sarif`.

## Multi-project and sharded coverage

Vitest's root config sets `test.projects` and the suite-wide coverage policy.
For sharded tests, collect coverage in each blob, then run the existing
percentage thresholds on the merged result. The importer runs the entire
collection and merge within one source snapshot before `ts-crap` scores it.

The [Vitest 5 fixture config](../tests/fixtures/frameworks/vitest.sharded.config.mjs)
defines `ui` and `service` projects and requires 100% line and function coverage.
Its [collector](../tests/fixtures/frameworks/collect-vitest-shards.mjs) runs two
`vitest run --shard` commands with the blob reporter and coverage enabled. Only
these commands set `VITEST_COVERAGE_SHARD=1`, which defers the percentage gate.
`vitest run --merge-reports` restores the thresholds and writes Istanbul JSON.

Run this example from the repository root in a POSIX shell with Rust and Node 24+.
The commands use the lockfile and run both shards in the same checkout.

```sh
cargo build --locked
repo="$PWD"
cd tests/fixtures/frameworks
npm ci --ignore-scripts
mkdir -p coverage
run_dir="$(mktemp -d coverage/vitest-shards.XXXXXX)"

node "$repo/scripts/import-coverage.mjs" --root . --format istanbul \
  --input "$run_dir/run/coverage/coverage-final.json" --output "$run_dir/native.json" -- \
  node collect-vitest-shards.mjs "$run_dir/run" &&
  "$repo/target/debug/ts-crap" --root . \
    --include 'packages/*/src/**/*.{ts,tsx}' --include 'packages/ui/coverage-gaps/*.tsx' \
    --threshold 4 --coverage "$run_dir/native.json" --require-coverage --fail-on-violation
```

A test failure or a failed percentage threshold stops the importer before it
publishes `native.json`. For this fixture, set `FIXTURE_PARTIAL=1` on the import
command in a fresh run directory to see the merged percentage gate fail. For
your project, use your own suite-wide thresholds and source patterns.

### Vitest on separate runners

The [matrix workflow](https://github.com/RuiCostafrg/typescript-crap/blob/main/.github/workflows/vitest-shards.yml)
uses the same workspace fixture. Two Ubuntu jobs check out the same commit,
install the locked dependencies, and each upload a coverage blob and a manifest.
A fresh job checks out that commit, downloads the artifacts from the current
workflow run, and checks that both expected shard IDs, source hashes, and blob
digests match before running `vitest run --merge-reports`. Vitest applies the
configured percentages to the merged result. The importer then publishes native
coverage for `ts-crap --require-coverage --fail-on-violation`.

To adapt the example, copy the workflow and its
[collection and merge script](../examples/ci/vitest-shards.mjs). Replace the
repository and actor check with your trusted contributor policy. Point both jobs
at your Vitest workspace and update the config path and source globs for that
workspace. Keep the fixture's `VITEST_COVERAGE_SHARD` switch so Vitest applies
your usual thresholds during the merge. The workflow uses the repository's
coverage helper scripts and a source-built scanner. You can use the matching
released helpers and scanner instead. Keep the same runner OS and absolute
project path in each job because Vitest's blob reports record absolute paths.

Use this flow with trusted contributors. The manifest detects mixed revisions,
changed source, and incomplete or mismatched artifacts. Coverage still comes
from the shard jobs and depends on the integrity of the test code and runners.

## GitHub Actions

```yaml
name: CRAP
on: pull_request
permissions:
  contents: read
jobs:
  crap:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - uses: actions/setup-node@949feb2413d6458794dcd2491c4babbbce0c15c1 # v7.1.0
        with:
          node-version: 24
      - run: npm ci
      - run: npx typescript-crap coverage --framework vitest --scan
```

Actions are pinned to commit SHAs, as in this repository's workflows. For a
reviewed baseline, changed-file (`--diff`) gating and retained JSON/SARIF reports,
start from [examples/ci/github-actions.yml](../examples/ci/github-actions.yml) and
[CI_ADOPTION.md](CI_ADOPTION.md). CI replays equivalent collection, baseline and gate
commands with real Vitest coverage, using `scripts/verify-ci-guide.py` in a synthetic
Git checkout with the installed helper bundle. The YAML file itself is not run.
It collects and gates in one job, which suits trusted contributors; for untrusted
PRs, split collection and gating as described in
[CI_ADOPTION.md](CI_ADOPTION.md#gate-committed-pr-changes).

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| `Vitest coverage needs @vitest/coverage-v8 or @vitest/coverage-istanbul` | Install one coverage provider package at your Vitest version. |
| `Coverage command failed: N` | A test or a coverage threshold failed. Fix it and rerun; nothing was published. |
| `Empty imported coverage` | No tests ran, or `coverage.include` misses your sources. |
| Gate fails with `files_missing_coverage` on test or config files | Add `include` (and `exclude`) to `ts-crap.json` so only sources are scored. |
| Warning lists files with no coverage records | Add them to `coverage.include`, or exclude them in `ts-crap.json`. |
| `Both Vitest and Jest configuration found` | Pass `--framework vitest`. |
| `could not be source-mapped` | Use the `v8` or `istanbul` provider; both remap to TypeScript. |

More messages and their fixes are in the
[helper guide](COVERAGE_HELPERS.md#troubleshooting-imports).
