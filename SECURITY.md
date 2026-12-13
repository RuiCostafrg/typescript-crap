# Security policy

Only **RuiCostafrg** maintains code and releases. Public bug reports and feature
requests belong in issues. Pull requests are limited to collaborators; do not
add collaborators unless intentionally changing this trust policy. Public forks
and redistribution remain permitted by the MIT license and GitHub’s public repo
model; forks cannot publish into this repository.

Report vulnerabilities privately through the repository’s Security tab rather
than disclosing exploit details in a public issue. Account passkeys/hardware-key
2FA and recovery codes remain the owner’s responsibility; repository automation
cannot enable or verify them.

## Release trust boundary

- CI runs read-only, with no publishing secrets. Issues/comments never execute
  workflows. The release workflow does not run on pull_request_target,
  workflow_run, issues, or comments.
- Only the numeric owner account ID may initiate release builds here. Version
  tags must be SemVer tags on commits already in main with successful main CI.
  Manual Release dispatch performs a dry run and never publishes.
- Main requires passing checks and a PR. The sole owner can bypass the independent
  review requirement **through a PR**; an owner cannot independently approve
  their own PR. CODEOWNERS documents the owner. This is an explicit single-owner
  trust model, not two-person review. Required checks remain a separate rule.
- The owner authorizes coding agents to act through the owner's GitHub account:
  to merge PRs once every check is green, and to approve the `release` and
  Homebrew tap environments. Where this document says the owner approves or
  merges on GitHub, that includes these agents, so an environment approval is a
  deliberate pause, not proof of human review. npm stage approval is the
  exception: it needs the owner's 2FA.
- New releases are immutable after publication: assets cannot be replaced.
- Release tags cannot be changed/deleted, and only repository admins (currently
  the sole owner) may create matching tags. Do not add other admins casually.
- Rust is pinned to 1.100.0 for distribution, Cargo.lock pins crate versions and
  registry checksums, dependencies are fetched with --locked, distribution builds run offline and
  reject any lockfile changes, and cargo-audit checks
  known advisories. Upgrades require maintainer review; an audit is not proof that
  a crate is free of malicious behavior.
- Actions are pinned to commits and an allowlist is enforced in repository
  settings. cargo-dist 0.34.0 archives are verified against committed SHA-256
  hashes before execution. No remote installer is piped into a shell in CI.
- Builds and smoke tests have contents:read only. Only publish receives
  contents:write and attestations:write. Only publish and publish-npm receive
  id-token:write, each after its own owner approval in the release environment,
  which accepts only v* tags and disallows admin bypass.
- Publishing uses a fresh hosted runner. It neither checks out source nor runs
  cargo-dist, built binaries, or downloaded scripts. Artifacts are data. GitHub
  provenance is generated with ephemeral OIDC credentials, then assets publish
  through the job’s temporary GITHUB_TOKEN. There are no persistent deploy keys,
  GitHub App private keys, or inherited secrets, and no persistent credential
  can publish a release or a package.
- One persistent personal token is optional: `HOMEBREW_TAP_DISPATCH_TOKEN`, a
  fine-grained token of the owner limited to the Homebrew tap repository with
  Actions read and write. It is stored only in the release environment, and only
  the `homebrew-tap` job reads it. That job has no repository permissions, checks
  out nothing, and starts the tap’s sync after a stable GitHub release. A leaked
  token could start, cancel or disable the tap’s workflows and delete their runs,
  but it has no permission to change the tap’s contents. The sync’s attestation
  check, environment approval and owner merge below still apply. Without the
  token the job does nothing.
- npm packages (`typescript-crap` and its five platform packages) publish from a
  separate `publish-npm` job in release.yml after the GitHub release, behind a
  second owner approval in the same release environment. That job has only
  contents:read, attestations:read and id-token:write. It uses npm trusted
  publishing: OIDC replaces any npm token, none is stored anywhere, and npm
  records provenance tying each version to release.yml at the tag. It installs
  npm 12.2.3 from a SHA-512-pinned tarball. It publishes only tarballs that the
  GitHub publish job attested, after checking every npm executable byte for byte
  against the attested release archive and the helpers against the attested
  helper bundle. It runs `npm stage publish` only (the trusted publisher allows
  nothing else): every version stays private until the owner approves it with
  2FA on npmjs.com or with `npm stage approve`, platform packages before the
  main package. The job summary lists each stage id. An older stable version gets the `backport`
  dist-tag, so it never moves `latest` back. The
  packages contain no install scripts; Linux uses the static musl executables.
- npm versions can't be republished with different contents, but npm offers no
  GitHub-style release immutability beyond that. A bad version is deprecated
  (`npm deprecate`); unpublishing is possible only when
  [npm's unpublish policy](https://docs.npmjs.com/policies/unpublish) allows it,
  which is narrow and stricter after 72 hours.
  A rerun skips versions already published with identical contents and stops at
  any difference.
- The Homebrew tap independently verifies a newer stable formula’s attestation
  against this workflow, tag and commit, then requires owner approval in its own
  homebrew environment. It opens an update PR using its own temporary token;
  the owner merges after read-only checks pass. The release workflow starts the
  sync when its dispatch token is set. It is also scheduled hourly and can be
  dispatched manually; GitHub can delay scheduled runs.

## Verifying downloads

For releases published by the hardened workflow, use:

```sh
version=VERSION
identity="https://github.com/RuiCostafrg/typescript-crap/.github/workflows/release.yml@refs/tags/v$version"
gh attestation verify ./ts-crap-aarch64-apple-darwin.tar.xz \
  --repo RuiCostafrg/typescript-crap \
  --cert-identity "$identity" \
  --source-ref "refs/tags/v$version" --deny-self-hosted-runners
```

Replace the platform archive and `VERSION` with the desired release. For a Unix
shell install, download the pinned `ts-crap-installer.sh` and verify it with the
same command before running it. The installer checks the chosen archive against
the embedded SHA-256 when `sha256sum` is available. Require that command before
running the script if you rely on its archive check. On macOS without
`sha256sum`, verify the platform archive directly.

For npm installs, `npm audit signatures` (npm 11 or later) checks the registry
signatures and the trusted-publishing provenance of `typescript-crap` and its
platform package; the published-release check requires both to verify. For a strict
commit binding, add --source-digest with the expected 40-character commit SHA.
Checksums alone detect corruption, not a compromised publisher. Attestations
identify origin, not whether the program is harmless. The original v0.1.0 release
predates this hardening and is not retroactively attested.

## Limits

GitHub, pinned action authors, toolchains, dependency sources and the owner account
are trust dependencies. No deployment design prevents all supply-chain attacks.
A repository admin can change protections. A malicious approved dependency can
still influence a build; least privilege limits credential exposure but does not
prove binary correctness. Release installers and installed tools run with the
user’s permissions; they are not a sandbox. Code signing/notarization requires
separate Apple/Windows signing credentials and is not configured here.

Daily advisory scans are the narrowly scoped scheduling exception: they run only
the default branch with read-only permissions and no publication secrets, even
when GitHub records a scheduling actor other than the owner. See
[reviewed dependency updates](CONTRIBUTING.md#dependency-auditing) for the
owner-authored PR process. Coverage and mutation checks are required alongside ordinary CI before
merging or releasing. New releases also require successful native Linux
distribution CI on the exact main source commit. Candidate musl archives and
Debian packages pass isolated runtime and package lifecycle checks before
publication; their checksums and provenance use the existing release publisher.
