# Adopt the CI gate with installed tools

For Node projects on v2.3.2 and later, the simplest setup is the npm
package: add `typescript-crap` as a dev dependency, so `npm ci` installs the
scanner and the matching helpers, and run `npx ts-crap ...` or
`npx typescript-crap coverage --framework vitest --scan` (or `--framework jest`)
in CI. The coverage command needs Node.js
24 or later in the CI job (the scanner alone runs on any maintained Node.js).
The rest of this page uses the release archives, which also suit
non-Node pipelines.

Use a published CLI and matching `ts-crap-coverage-helpers.zip` from the same
release. The [copyable workflow](../examples/ci/github-actions.yml) targets the
published [v4.2.1 release](https://github.com/RuiCostafrg/typescript-crap/releases/tag/v4.2.1).
It needs 2.4.0 or later, where the helpers read `excluded_directories` from the
policy given with `--config`. When changing the version, select a reviewed
release and keep its CLI/helper versions identical.

The example uses Node 24, Vitest's installed Istanbul provider, and an Ubuntu
26.04 runner for the prebuilt GNU binary. Install/configure Vitest and
`@vitest/coverage-istanbul` in your project first and commit the lockfile. Adapt
`npm ci` and the test command to your existing project; the generic importer can
also run Jest or another compatible reporter. Use JSON when default-argument
initializers matter: LCOV line records can omit their declaration-line evidence.

For test suites split across projects and shards, run the framework's coverage
gate on the combined report before importing it. See the runnable
[Vitest](VITEST.md#multi-project-and-sharded-coverage) and
[Jest](JEST.md#multi-project-and-sharded-coverage) recipes.

The [Vitest matrix workflow](https://github.com/RuiCostafrg/typescript-crap/blob/main/.github/workflows/vitest-shards.yml)
runs shards on separate GitHub-hosted runners and merges their coverage in a
fresh job. See [Vitest on separate runners](VITEST.md#vitest-on-separate-runners)
for checkout and artifact requirements.

## Establish the reviewed baseline

Install the CLI using a documented release installer or checksum-verified archive,
and extract the matching helper bundle. Set `TS_CRAP_HELPERS` to its directory.
Start with a clean checkout of the intended base revision and commit policy:

```json
{
  "version": 1,
  "include": ["src/**/*.ts", "src/**/*.tsx"],
  "exclude": ["**/*.test.ts", "**/*.test.tsx"],
  "threshold": 10,
  "require_coverage": true,
  "fail_on_empty": false
}
```

`fail_on_empty: false` allows PRs with no selected implemented functions. Enable
it if empty selections should block your workflow. Missing coverage never means
fully covered code. A zero hit is valid evidence of an uncovered statement.

```sh
run_dir=$(mktemp -d)
node "$TS_CRAP_HELPERS/import-coverage.mjs" --root . --format istanbul \
  --input "$run_dir/raw/coverage-final.json" --output "$run_dir/native.json" -- \
  npx vitest run --coverage --coverage.provider=istanbul \
  --coverage.reporter=json --coverage.reportsDirectory="$run_dir/raw"
set +e
ts-crap --coverage "$run_dir/native.json" --write-baseline crap-baseline.json
status=$?
set -e
if [ "$status" -gt 1 ]; then exit "$status"; fi
```

With gate enforcement enabled, baseline creation can exit 1 for existing
score/completeness violations and still write a valid snapshot. Review the
absolute report, fix missing evidence, and
commit `ts-crap.json` and `crap-baseline.json` through your normal review process.
An empty or invalid report is not a baseline. Baselines never waive completeness
requirements. Keep the baseline and gate policy under code-owner review; update
them deliberately when policy changes or accepted debt is reviewed. CI must not
automatically rewrite a baseline to make a failing change pass.

## Gate committed PR changes

Copy the example workflow into your repository. It checks out the PR head SHA,
fetches full history, and disables persisted checkout credentials. `--diff` uses
the merge-base of the supplied base ref and HEAD; a shallow/missing base or a
working-tree source edit is an input error. A default synthetic merge checkout can
select a different history, so the workflow explicitly selects the PR head.

The workflow reads baseline and policy from the base commit into its temporary
run directory. It passes that policy with `--config` to both the coverage helper
and the scanner. The helper would otherwise read `excluded_directories` from the
PR's own `ts-crap.json`, so a PR that changes the list could fail collection or
leave files without coverage. Gate decisions therefore use the approved policy
while analyzing committed PR source. Policy/baseline changes need review and
landing on the base before they affect later PRs; threshold mismatches fail with
exit 2.

Every collection gets a new directory. Both the raw report and native output must
be absent before the importer starts; never recycle a previous coverage report.
The importer snapshots TypeScript before running tests and verifies unchanged
bytes afterward. Stale source, a failing test command, or an unmappable location
prevents native report publication. Source edits made by code generation or tests
must be completed and committed before collection/diff gating.

Reports are generated twice from the same fresh native coverage: JSON and SARIF.
A valid gate failure still writes both reports. The workflow preserves their exit
codes and uses `if: always()` for artifact upload. Collector/input failures can
leave fewer artifacts; a successful upload does not change the gate result.

| Exit | Meaning | Action |
| --- | --- | --- |
| 0 | Gate passes | Continue CI. |
| 1 | Score/regression/completeness/empty-selection failure | Review reports and fix code/evidence or review policy separately. |
| 2 | Invalid arguments, inputs, source identity, history, or output | Fix the setup; recollect coverage after source changes. |

Git is required for diff mode. The `--pr` convenience lookup additionally requires
authenticated `gh` and a checkout of that PR's exact head; the example uses an
explicit base SHA so the gate itself needs no GitHub API credential. Collection
executes trusted project commands with the runner's permissions, so use normal PR
isolation and read-only permissions for untrusted contributions.

The copyable workflows collect and gate in **one job**. The PR's test code runs
before the gate with write access to the workspace, the downloaded `ts-crap` and
helpers, and the policy and baseline copies taken from `BASE_SHA`. A malicious
test could therefore change what the gate reads. That is acceptable for trusted
contributors. For untrusted PRs such as forks, split the work:

1. A collection job runs the tests and uploads only the native coverage file.
2. A gate job, with no access to the collection workspace, does a clean checkout
   of the exact PR head, downloads and verifies the release tools itself, takes
   `ts-crap.json` and `crap-baseline.json` from `BASE_SHA`, and scans with the
   downloaded coverage.

This protects the tools, policy and baseline. The coverage itself still comes
from the PR's tests: the scanner checks each record against the gate job's own
source hashes, but test code can still inflate hit counts for those files.
Coverage-based results for untrusted PRs are therefore advisory unless collection
runs in an environment you trust. Rust/compiler
installation is unnecessary for the downloaded CLI.

## GitHub Action

The repository root contains a composite [setup action](https://github.com/RuiCostafrg/typescript-crap/blob/main/action.yml). It
replaces the manual install step in the example workflow. It installs the
`version` you choose (2.2.1 or newer, no `latest`) for the runner:

| Runner | Release archive |
| --- | --- |
| Linux x86-64 / ARM64 | static musl (`*-unknown-linux-musl`), so any glibc version works |
| macOS Apple Silicon / Intel | `*-apple-darwin` |
| Windows x86-64 | `x86_64-pc-windows-msvc` |

Before anything downloaded runs, the action:

1. Downloads the archive with `gh` into a fresh directory
   under `RUNNER_TEMP`, making up to three attempts when the error is transient.
   Meanwhile it fetches the Sigstore trusted root once per install
   (`gh attestation trusted-root`, a full TUF refresh). Either failing stops the
   install.
2. Once both are done, runs `gh attestation verify --custom-trusted-root` with an exact
   `--cert-identity` for this
   repository's `release.yml` at `refs/tags/vVERSION`, plus `--source-ref` and
   `--deny-self-hosted-runners`. An exact identity is used because `gh`
   2.101.0 and older match `--signer-workflow` only as a prefix
   ([GHSA-wjmr-j3rp-mh2g](https://github.com/cli/cli/security/advisories/GHSA-wjmr-j3rp-mh2g))
   and compare `--source-ref` case-insensitively
   ([GHSA-4mq3-hpgx-9cx8](https://github.com/cli/cli/security/advisories/GHSA-4mq3-hpgx-9cx8)).
   Some hosted images still ship such versions, for example 2.98.0 on
   `macos-26` Intel.
3. Reads the subjects of the verified attestation and requires every subject
   named like the archive to carry the archive's SHA-256. `gh` alone accepts any
   attested subject with a matching digest, so this stops another attested
   release asset, such as a different platform's archive, standing in for the
   one requested. The unsigned `.sha256` file is no longer used.
4. Requires exactly one executable that reports `ts-crap VERSION`, then adds
   its directory to `PATH`.

With `helpers: true` it verifies and extracts the matching
`ts-crap-coverage-helpers.zip` the same way and sets `TS_CRAP_HELPERS`.
The release repository and signer workflow are fixed in the action and are
not inputs. No remote script is piped into a shell. The action needs `gh` (preinstalled on
GitHub-hosted runners) and only read access through the default `token`.

```yaml
permissions:
  contents: read
steps:
  - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
    with:
      ref: ${{ github.event.pull_request.head.sha }}
      fetch-depth: 0
      persist-credentials: false
  - uses: RuiCostafrg/typescript-crap@<full commit SHA> # vX.Y.Z
    with:
      version: 4.2.1
      helpers: true
  # ts-crap and $TS_CRAP_HELPERS are now available to later steps.
```

To run the gate in the action, set `scan: true` and give the arguments in
`args`, one per line. Each line is passed as one argument and never evaluated by a
shell, so paths with spaces need no quoting. With `sarif: true` the scan
runs once with `--format sarif --output` placed before your `args`, so the
report and the gate result always come from the same run. When `--root`
is a subdirectory of the checkout, the action rewrites the report's paths to be
relative to the checkout so code scanning can find the files (this needs
`python3`, which hosted runners have). It then prints a one-line summary per
SARIF result. Scan output is printed with workflow commands suspended, so
paths or function names in a PR cannot forge annotations. In that mode, `--format`,
`--output`, `-o`, `--only-failing`, `--sort` and `--top`
are rejected before `--`. `--report FORMAT=PATH` is still accepted, so an
`args` line such as `--report=html=crap.html` also writes a complete HTML report
from the same scan for an artifact (or `--report=junit=crap-junit.xml` for a
test-report action). `upload-sarif: true` uploads the report to code
scanning with a pinned `github/codeql-action/upload-sarif`; only that job needs
`security-events: write`. Grant it only on trusted events such as `push`, not
on `pull_request` jobs. Private repositories also need `actions: read` and
GitHub Code Security enabled:

```yaml
jobs:
  crap:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      security-events: write
      actions: read # private repositories only
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - uses: RuiCostafrg/typescript-crap@<full commit SHA> # vX.Y.Z
        with:
          version: 4.2.1
          scan: true
          sarif: true
          upload-sarif: true
          args: |
            --threshold
            15
            src
```

The scan's exit code is the `exit-code` output (0 pass, 1 gate failure, 2
invalid input). When a report is produced, the action uploads it before
failing on a non-zero result, so gate failures still reach code scanning.
Invalid input can stop the scan before any report exists, and then nothing is
uploaded. Use `continue-on-error`
on the step to report without blocking.

With `scan: true`, the action also writes a job summary: the gate result, the
report totals, an incomplete-selection note, and up to 20 failing functions
with the highest CRAP scores. It comes from a JSON report of the same scan
(`--report json=` into the runner's temporary directory), so it needs ts-crap
4.1.0 or newer and `python3`; with an older `version` the scan runs without a
summary. File and function names are written as code spans, so a pull
request cannot add links, images or HTML to the summary. Set
`job-summary: false` to turn it off. Other outputs: `version`, `target`,
`bin-dir`, `executable`, `helpers-dir` and `sarif-file`. For coverage-gated
PRs, install with the action and keep the collection and gate commands from
the example workflow.

`sarif-category` defaults to upload-sarif's own category for the workflow
and job. Set distinct categories when one job uploads more than one scan,
otherwise later uploads replace earlier ones. `sarif` requires `scan`, and
`upload-sarif` requires `sarif`. Inconsistent or non-boolean inputs fail
before anything is downloaded. The `token` is passed only to `gh`; the
downloaded binary runs without it.

See the [Action verification decision](adr/0004-verify-action-assets-with-fresh-trust.md)
for why the trust root is fetched on every install.

### Choosing the action ref

The action ref (after `@`) and the `version` input are independent. The ref
selects the action's own scripts, which do the verification. `version` selects
the ts-crap release they install. There are three ways to reference the action:

| Ref | Example | Changes when | Trade-off |
| --- | --- | --- | --- |
| Full commit SHA (**recommended**) | `@<full commit SHA> # vX.Y.Z` | Never | Most secure: the code you reviewed is the code that runs, even if a tag or branch moved. It is the only form accepted where SHA pinning is enforced, as it is in this repository. Dependabot can update it, and the comment records the release it came from. |
| Release tag | `@vX.Y.Z` | Never here | Readable and immutable in this repository, where release tags cannot move or be deleted. You still trust that rule; a SHA does not. Works from the first release that contains the action. |
| Floating major | `@v4` | With every 4.x release | Picks up fixes automatically, but the code that verifies your downloads can change without review. Rejected where SHA pinning is enforced. **Not offered yet:** release tags matching `v*` are immutable, so a moving `v4` would need a separate ref scheme. |

Use the full commit SHA of a release commit with a `# vX.Y.Z` comment, as the
examples above do. Until a release contains the action, use a commit on `main`. Get it with
`git ls-remote https://github.com/RuiCostafrg/typescript-crap 'refs/tags/vX.Y.Z^{}'`.
Release tags are annotated, and the `^{}` suffix returns the commit rather
than the tag object.

For the owner's commits and PRs, [Action CI](https://github.com/RuiCostafrg/typescript-crap/blob/main/.github/workflows/github-action.yml)
runs the action against the published v4.2.1 release on Ubuntu 26.04 and 24.04
(x86-64 and ARM64), macOS Apple Silicon and Intel, and Windows x86-64. It
checks the Linux binary is static, scans with SARIF, uploads to code scanning
(on pushes to `main` and manual runs only, so PR runs keep read-only tokens),
and checks that gate failures, invalid input, `latest`, unsupported and
unpublished versions fail. Like the other workflows, it skips jobs for other
actors. Unit tests in `tests/test_github_action.py` cover
tampered, misbound and unattested assets with a fake `gh`.

## Executable verification and release evidence

`verify-ci-guide.py` creates a separate clean Git checkout, extracts installed
helper bytes, and exercises reviewed baseline creation, empty PRs, comment-only
changes, a PR that changes `excluded_directories` (the reviewed policy still
applies), a regression, deterministic fresh repeats, JSON/SARIF artifacts on
exit 1, and stale-input rejection while preserving prior artifacts. It verifies
the baseline stays unchanged. CI runs it with direct Node, actual Vitest JSON
collection, and Jest through the one-step `coverage-run.mjs` command that
[the Jest workflow](../examples/ci/github-actions-jest.yml) uses. These runs replay
equivalent collection, baseline and gate commands in a synthetic checkout with
their own policy and baseline; the YAML files, including their `git show`,
`--config` and artifact steps, are not executed themselves. Release archive
verification runs it with the packaged CLI/helpers.

```sh
python3 scripts/bundle-coverage.py target/helper-bundle
python3 scripts/verify-ci-guide.py \
  --archive target/helper-bundle/ts-crap-coverage-helpers.zip \
  --scanner target/debug/ts-crap
# Exact Vitest collection path (after npm ci --prefix tests/tooling):
python3 scripts/verify-ci-guide.py \
  --archive target/helper-bundle/ts-crap-coverage-helpers.zip \
  --scanner target/debug/ts-crap --vitest tests/tooling/node_modules/vitest/vitest.mjs
# One-step Jest collection (same tooling install):
python3 scripts/verify-ci-guide.py \
  --archive target/helper-bundle/ts-crap-coverage-helpers.zip \
  --scanner target/debug/ts-crap --jest tests/tooling/node_modules/jest/bin/jest.js
```

A [clean published-tool run](https://github.com/RuiCostafrg/typescript-crap/actions/runs/40494926411)
passed with v1.0.0's checksum/provenance-verified CLI and helper archive on all
five targets: Linux ARM64/x86-64, macOS ARM64/Intel, and Windows x86-64. The Linux
x86-64 job additionally passed actual Vitest/Istanbul collection.

For each new release, after publication and live Homebrew synchronization, dispatch
[Verify published adoption](https://github.com/RuiCostafrg/typescript-crap/blob/main/.github/workflows/verify-published.yml) with the
published version and previous upgrade fixture. Keep guide verification enabled.
It downloads checksum/provenance-verified published CLI/helpers, runs this clean
project on all five archive targets (plus actual Vitest on Linux x86-64), and
checks live Homebrew URLs on its three supported targets. Keep the workflow
run URL and source commit with the release evidence.

Hosted [contract/guide CI](https://github.com/RuiCostafrg/typescript-crap/actions/runs/40420847597)
passed on `bf8a52d7be37c871939746bfe3ceae807e2bdf49` with Node 24 and both
collection paths. That run used candidate helpers before publication; the v1.0.0
published-tool run above supplies the subsequent public-download evidence.
