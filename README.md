<img alt="Workshop dog illustration for typescript-crap" src="docs/workshop-mascot.webp" width="640">

# ts-crap

**Find the TypeScript functions most worth testing next.** ts-crap combines
cyclomatic complexity with line coverage, so two equally complex functions can
get very different scores. Start with a ranked list, then gate only new or
worsening violations in CI.

[Install](#install) · [Coverage](#use-coverage-from-your-tests) · [Reports](#scan-and-report) · [CI](#gate-pull-requests) · [Benchmarks](#performance) · [Guides](#documentation)

## Install

Run these commands in your TypeScript project. The npm package is
`typescript-crap`; the installed command is `ts-crap`.

```sh
npm install --save-dev --save-exact typescript-crap
npx ts-crap --root . --only-failing --sort crap --top 20
```

This lists up to 20 functions flagged by policy. **No coverage input means 0%
coverage for scoring.** Treat the first list as a complexity screen, not proof
that your tests missed those functions.

<details>
<summary>One-off runs, Yarn, Homebrew and standalone binaries</summary>

For a one-off run, use `npx typescript-crap@4.2.0`. Keep optional npm
dependencies enabled so your package manager installs the platform binary.
On Yarn Plug'n'Play, run `yarn ts-crap`.

Prebuilt binaries support macOS (Apple Silicon and Intel), Linux (x86-64 and
ARM64), and Windows (x86-64). The scanner runs without Node or Rust. On
Android/Termux, build from source.

- **Homebrew** — `brew install RuiCostafrg/tap/ts-crap`.
- **Standalone** — shell and PowerShell installers and verified archives are
  available on [GitHub Releases](https://github.com/RuiCostafrg/typescript-crap/releases/latest).
  See [download verification](SECURITY.md#verifying-downloads) and
  [Linux distribution](docs/LINUX_DISTRIBUTION.md) for musl, glibc, and Debian packages.
- **Source** — run `cargo install --locked --path .` from this checkout with
  Rust 1.90+ and a C compiler.

</details>

## Use coverage from your tests

With Node 24+ and Vitest or Jest installed, configure coverage to include your
TypeScript sources and set `include` in `ts-crap.json` to scan those same sources.
The [Vitest](docs/VITEST.md) and [Jest](docs/JEST.md) quickstarts have copyable
configurations. Vitest also needs a matching provider such as
`@vitest/coverage-v8`. Then collect coverage and scan in one command.

```sh
npx typescript-crap coverage --framework vitest --scan
# For Jest, use --framework jest.
```

On Yarn Plug’n’Play, set `nodeLinker: node-modules` for coverage collection.
The collector binds coverage to the source bytes it tested. Collect fresh evidence
after editing a file; don't apply a stale report to changed code.

### Read a score

`CRAP = complexity² × (1 − coverage)³ + complexity`, where coverage is a fraction
from 0 to 1. The default threshold is 10; only scores **above** it violate that rule.

| Complexity | Line coverage | Score | Above 10? |
| ---: | ---: | ---: | --- |
| 4 | 0% | 20 | Yes |
| 4 | 50% | 6 | No |
| 4 | 100% | 4 | No |

See the [scoring contract](docs/CLI.md#scoring-contract) and
[coverage helpers](docs/COVERAGE_HELPERS.md) for standalone collection, Istanbul
and LCOV imports.

### Which check should I use?

| Your question | Start here |
| --- | --- |
| Are there too many paths through a function? | [ESLint's complexity rule](https://eslint.org/docs/latest/rules/complexity) checks that directly, without running tests. |
| Which complex functions are poorly covered? | **ts-crap** ranks individual functions and can compare a PR with a baseline. |
| Would a test catch an incorrect condition? | [Oximut](https://github.com/RuiCostafrg/oximut) mutates code. A covered line alone can't answer this. |

You can also [import Oximut evidence](docs/MUTATION_EVIDENCE.md) for a separate
gate on surviving or uncovered mutants.

## Scan and report

```sh
# Scan a directory and a file.
npx ts-crap --root . src packages/api/index.ts

# Score all functions in files changed since the merge base with origin/main.
npx ts-crap --root . --diff origin/main --threshold 20

# Use previously collected ts-crap coverage and write a browsable report.
npx ts-crap --root . --coverage coverage.json --format html --output report.html
```

The scanner supports `.ts`, `.tsx`, `.mts`, and `.cts` implementation files.
It writes text by default and also supports JSON, XML, HTML, SARIF, JUnit XML
and GitLab Code Quality; `--report FORMAT=PATH` writes several from one scan. A
valid scan writes its report even when the gate fails. Direct scans are advisory
by default: add `--fail-on-violation` or set `TS_CRAP_FAIL_ON_VIOLATION=1` to
return exit **1** on a gate failure (3.x always did; see the
[4.0 migration guide](docs/MIGRATING_TO_V4.md)). `--only-failing` filters text,
HTML, JSON, and XML reports; SARIF, JUnit and Code Quality reports are always
complete and reject it.
Invalid input or scan errors return exit **2**. See the
[CLI reference](docs/CLI.md) for Git and PR modes, `ts-crap.json`, coverage
completeness, and report options. Tests, mocks and generated files are scored
unless you
[ignore them in `ts-crap.json`](docs/CLI.md#ignore-tests-mocks-and-generated-files).

## Gate pull requests

After checking out the PR, add this step to install ts-crap and run a
full-project scan. It pins both the action commit and the scanner version.

```yaml
- uses: RuiCostafrg/typescript-crap@366e9fb12814307d238be1c8fbcbb2afe37c1a97 # v4.2.0
  with:
    version: 4.2.0
    scan: true
```

**This Action enforces the gate**: its [scan script](action/scan.sh) sets
`TS_CRAP_FAIL_ON_VIOLATION=1`. Direct CLI scans are advisory unless you opt in.
The Action verifies release provenance and the archive digest before installing.
The minimal example doesn't generate coverage; add [coverage collection](#use-coverage-from-your-tests)
before judging test quality.

For an existing codebase, capture a baseline with the same scope, policy and
coverage settings you'll use in CI. Assuming a fresh `coverage.json`:

```sh
npx ts-crap --root . --coverage coverage.json --write-baseline crap-baseline.json
```

Review and commit the baseline. For subsequent scans, regenerate coverage first:

```sh
npx ts-crap --root . --coverage coverage.json --baseline crap-baseline.json --fail-on-violation
```

See the [CI adoption guide](docs/CI_ADOPTION.md) for checkout history, baseline
review and SARIF uploads.

## Performance

**431,594 functions in 15,246 VS Code files.** The compact-score build
(`76677b6`, before v3.0.0) scanned commit `f42f0a1` and wrote a 184 MB JSON
report. The scanner reported 50 syntax errors. The candidate and v2.6.1
produced byte-identical JSON, including those diagnostics.

| Linux build | Scan + JSON, median (range) | Peak RSS, v2.6.1 → compact-score build |
| --- | ---: | ---: |
| glibc | 15.2 s (15.2–15.4 s) | 259 → 242 MiB |
| static musl | 19.1 s (19.0–19.2 s) | 213 → 201 MiB |

**What changed:** lower median peak RSS in this run. The timing ranges overlap
with v2.6.1 on both builds, so this is not evidence of a speedup. The benchmark
used one Linux x86-64 GitHub runner on November 20, 2026, three runs per build
after warmup, an initially absent output file and no test or coverage collection.
These are not timings for 4.x or for a competing tool.

[Raw data and report hashes](docs/measurements/vscode-hosted-compact-score-2026-11-20.json) · [Reproduce the benchmark](docs/PERFORMANCE.md#real-corpus-benchmark)

<details>
<summary>Meet the Workshop mascot 🐾</summary>

![Illustrated brindle Workshop dog, typescript-crap mascot](docs/workshop-mascot.gif)

[View the still illustration](docs/workshop-mascot.webp).

[More project mascots at Rui’s Workshop](https://rui-dog-portfolio.joseruiacosta.chatgpt.site).

</details>

## Documentation

- [Versioned JSON schemas](schemas/README.md) and the [compatibility contract](docs/COMPATIBILITY.md).
- [Optional Oximut mutation gate](docs/MUTATION_EVIDENCE.md) for surviving and uncovered mutants.
- [4.0 migration guide](docs/MIGRATING_TO_V4.md) for direct CLI users in CI, and the
  [3.0 migration guide](docs/MIGRATING_TO_V3.md) for Rust library users.
- [Changelog](CHANGELOG.md), [contributor guide](CONTRIBUTING.md), and [security policy](SECURITY.md).

Report bugs and feature requests through [GitHub Issues](https://github.com/RuiCostafrg/typescript-crap/issues).
Pull requests are restricted to collaborators. Licensed under [MIT](LICENSE).
