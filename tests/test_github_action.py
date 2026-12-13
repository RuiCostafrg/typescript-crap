"""Regression tests for the GitHub Action's install and scan scripts."""
import hashlib
import io
import json
import re
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BASH = shutil.which('bash')
INSTALL = ROOT / 'action/install.sh'
SCAN = ROOT / 'action/scan.sh'
SUMMARY = ROOT / 'action/summary.py'
IDENTITY = 'https://github.com/RuiCostafrg/typescript-crap/.github/workflows/release.yml@refs/tags/v2.2.1'

FAKE_GH = r'''#!/usr/bin/env python3
import fnmatch, hashlib, json, os, re, shutil, sys, time
args = sys.argv[1:]
with open(os.environ['GH_CALLS'], 'a') as calls:
    calls.write(json.dumps(args) + '\n')
marks = os.environ.get('GH_MARKS')

def wait_for(mark):
    for _ in range(600):
        if os.path.exists(os.path.join(marks, mark)):
            return True
        time.sleep(0.05)
    return False

if args[:2] == ['release', 'download']:
    if 'GH_REQUIRE_OVERLAP' in os.environ and not wait_for('root-started'):
        sys.exit('the trusted root was not fetched during the download')
    failures = os.environ.get('GH_DOWNLOAD_FAILURES')
    if failures:
        with open(failures) as f:
            remaining = int(f.read() or 0)
        if remaining:
            with open(failures, 'w') as f:
                f.write(str(remaining - 1))
            sys.exit(os.environ.get('GH_DOWNLOAD_ERROR', 'HTTP 500 (https://api.github.com/repos/x/releases/assets/1)'))
    patterns = [args[i + 1] for i, a in enumerate(args) if a == '--pattern']
    destination = args[args.index('--dir') + 1]
    source = os.path.join(os.environ['GH_RELEASES'], args[2])
    if not os.path.isdir(source):
        sys.exit('release not found')
    matched = [name for name in os.listdir(source)
               if any(fnmatch.fnmatchcase(name, p) for p in patterns)]
    if not matched:
        sys.exit('no assets match the file pattern')
    for name in matched:
        shutil.copy(os.path.join(source, name), destination)
elif args[:2] == ['attestation', 'verify']:
    if os.path.basename(args[2]) in os.environ.get('GH_UNATTESTED', '').split():
        sys.exit('no matching attestation')
    with open(args[2], 'rb') as asset:
        digest = hashlib.sha256(asset.read()).hexdigest()
    tag = args[args.index('--source-ref') + 1].removeprefix('refs/tags/')
    with open(os.path.join(os.environ['GH_RELEASES'], tag, 'attestations.json')) as f:
        attestations = json.load(f)
    # Like gh: attestations are found by the file's digest, under any name.
    found = [a for a in attestations if any(s['digest']['sha256'] == digest for s in a)]
    if not found:
        sys.exit('no matching attestation')
    if '--format' in args:
        assert args[args.index('--format') + 1] == 'json'
        query = re.fullmatch(r'\.\[\]\.verificationResult\.statement\.subject\[\] \| '
                             r'select\(\.name == "([^"\\]+)"\) \| \.digest\.sha256',
                             args[args.index('--jq') + 1])
        assert query, args
        end = '\r\n' if 'GH_ATTEST_CRLF' in os.environ else '\n'
        if 'GH_ATTEST_RAW' in os.environ:
            sys.stdout.write(os.environ['GH_ATTEST_RAW'])
        else:
            for attestation in found:
                for subject in attestation:
                    if subject['name'] == query[1]:
                        print(subject['digest']['sha256'], end=end)
        sys.stdout.flush()
        if 'GH_VERIFY_FAIL_AFTER_PRINT' in os.environ:
            sys.exit('verification failed after printing')
elif args[:2] == ['attestation', 'trusted-root']:
    if marks:
        open(os.path.join(marks, 'root-started'), 'w').close()
    time.sleep(float(os.environ.get('GH_TRUSTED_ROOT_DELAY', '0')))
    if marks:
        open(os.path.join(marks, 'root-finished'), 'w').close()
    if 'GH_NO_TRUSTED_ROOT' in os.environ:
        sys.exit('tuf refresh failed')
    if 'GH_EMPTY_TRUSTED_ROOT' not in os.environ:
        print('{"mediaType":"trusted-root"}')
else:
    sys.exit('unexpected gh call')
'''

FAKE_TS_CRAP = '''#!/bin/sh
if [ "$1" = --version ]; then
  printf '%s' "${GH_TOKEN:-}${GITHUB_TOKEN:-}" > "$SCAN_CALLS.token"
  echo "ts-crap REPORTED"; exit 0
fi
for argument in "$@"; do printf '%s\\n' "$argument" >> "$SCAN_CALLS"; done
echo --- >> "$SCAN_CALLS"
status=${TEXT_STATUS:-0}
while [ $# -gt 0 ]; do
  case "$1" in
    --output) printf '%s' "$SARIF_REPORT" > "$2"; status=${SARIF_STATUS:-0} ;;
    --report)
      case "$2" in
        json=*) if [ -n "${JSON_REPORT:-}" ]; then printf '%s' "$JSON_REPORT" > "${2#json=}"; fi ;;
      esac ;;
  esac
  shift
done
exit "$status"
'''


def json_report(functions=(), **fields):
    report = {'version': 1, 'threshold': 5.0, 'files_scanned': 2, 'failed': False,
              'files_missing_coverage': 0, 'functions_missing_coverage': 0,
              'completeness_failed': False, 'functions': list(functions)}
    report.update(fields)
    return report


def function(name, crap, failed=True, path='src/a.ts', line=1, complexity=3, coverage=0.5):
    return {'path': path, 'name': name, 'line': line, 'column': 1, 'complexity': complexity,
            'coverage': coverage, 'crap': crap, 'failed': failed}


FAILED_REPORT = json_report([function('pass', 2.0, failed=False),
                             function('discount', 12.0, path='src/pricing.mts', line=4, coverage=0.25)],
                            failed=True)
SUMMARY_FAILED = """## ts-crap: CRAP gate failed :x:

| Threshold | Files | Functions | Failing | Missing coverage |
| ---: | ---: | ---: | ---: | --- |
| 5 | 2 | 2 | 1 | 0 files, 0 functions |

### Failing functions (1 of 1, highest CRAP first)

| Function | Location | CC | Coverage | CRAP |
| --- | --- | ---: | ---: | ---: |
| `discount` | `src/pricing.mts`:4 | 3 | 25.0% | 12.000 |

"""


SARIF_EMPTY = '{"version":"2.1.0","runs":[{"results":[]}]}'
SARIF_WITH_RESULT = ('{"version":"2.1.0","runs":[{"results":[{"message":{"text":"discount has CRAP 12.000 '
                     '(threshold 5)"},"locations":[{"physicalLocation":{"artifactLocation":'
                     '{"uri":"src/pricing.mts"},"region":{"startLine":1}}}]}]}]}')


def tar_xz(entries):
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode='w:xz') as archive:
        for name, contents in entries:
            entry = tarfile.TarInfo(name)
            entry.size = len(contents)
            entry.mode = 0o755
            archive.addfile(entry, io.BytesIO(contents))
    return data.getvalue()


def executable_zip(entries):
    data = io.BytesIO()
    with zipfile.ZipFile(data, 'w') as archive:
        for name, contents in entries:
            entry = zipfile.ZipInfo(name)
            entry.create_system = 3
            entry.external_attr = 0o755 << 16
            archive.writestr(entry, contents)
    return data.getvalue()


def helper_zip():
    data = io.BytesIO()
    with zipfile.ZipFile(data, 'w') as archive:
        archive.writestr('ts-crap-coverage-helpers/coverage.mjs', 'export {}\n')
    return data.getvalue()


class ActionScripts(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)
        self.bin = self.root / 'fake-bin'
        self.bin.mkdir()
        (self.bin / 'gh').write_text(FAKE_GH)
        (self.bin / 'gh').chmod(0o755)
        self.releases = self.root / 'releases'
        self.runner_temp = self.root / 'runner temp'
        self.runner_temp.mkdir()
        for name in ['path', 'output', 'env', 'calls', 'scan-calls']:
            (self.root / name).write_text('')

    def tearDown(self):
        self.temporary.cleanup()

    def publish(self, version='2.2.1', target='x86_64-unknown-linux-musl', reported=None,
                archive=None, checksum=None, helpers=True, attest=None):
        release = self.releases / f'v{version}'
        release.mkdir(parents=True, exist_ok=True)
        name = f'ts-crap-{target}.tar.xz'
        executable = FAKE_TS_CRAP.replace('REPORTED', reported or version).encode()
        raw = archive if archive is not None else tar_xz(
            [(f'ts-crap-{target}/ts-crap', executable), (f'ts-crap-{target}/LICENSE', b'MIT')])
        (release / name).write_bytes(raw)
        digest = hashlib.sha256(raw).hexdigest()
        (release / f'{name}.sha256').write_text(
            checksum if checksum is not None else f'{digest} *{name}\n')
        if helpers:
            bundle = helper_zip()
            (release / 'ts-crap-coverage-helpers.zip').write_bytes(bundle)
            (release / 'ts-crap-coverage-helpers.zip.sha256').write_text(
                f'{hashlib.sha256(bundle).hexdigest()}  ts-crap-coverage-helpers.zip\n')
        self.attest(release, attest)
        return name

    @staticmethod
    def attest(release, attest=None):
        # One release attestation names every asset with its SHA-256, like
        # release.yml's. attest(subjects) may return replacement attestations.
        subjects = [{'name': p.name, 'digest': {'sha256': hashlib.sha256(p.read_bytes()).hexdigest()}}
                    for p in sorted(release.iterdir()) if p.name != 'attestations.json']
        attestations = attest(subjects) if attest else [subjects]
        (release / 'attestations.json').write_text(json.dumps(attestations))

    def run_script(self, script, **variables):
        environment = {
            'PATH': f'{self.bin}{os.pathsep}{os.environ["PATH"]}',
            'HOME': str(self.root),
            'GH_CALLS': str(self.root / 'calls'),
            'GH_RELEASES': str(self.releases),
            'SCAN_CALLS': str(self.root / 'scan-calls'),
            'RUNNER_OS': 'Linux', 'RUNNER_ARCH': 'X64',
            'RUNNER_TEMP': str(self.runner_temp),
            'GITHUB_PATH': str(self.root / 'path'),
            'GITHUB_OUTPUT': str(self.root / 'output'),
            'GITHUB_ENV': str(self.root / 'env'),
            'SARIF_REPORT': SARIF_EMPTY,
        }
        environment.update(variables)
        cwd = environment.pop('WORKDIR', self.root)
        return subprocess.run([BASH, str(script)], env=environment,
                              capture_output=True, text=True, cwd=cwd)

    def install(self, version='2.2.1', **variables):
        return self.run_script(INSTALL, TS_CRAP_ACTION_VERSION=version, **variables)

    def outputs(self):
        lines = (self.root / 'output').read_text().splitlines()
        return dict(line.split('=', 1) for line in lines)

    def assert_rejected(self, result, message):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(message, result.stderr)
        self.assertEqual((self.root / 'path').read_text(), '')
        self.assertEqual((self.root / 'output').read_text(), '')

    def test_installs_attested_static_linux_build_on_path(self):
        for arch, target in [('X64', 'x86_64-unknown-linux-musl'),
                             ('ARM64', 'aarch64-unknown-linux-musl')]:
            with self.subTest(arch=arch):
                (self.root / 'path').write_text('')
                (self.root / 'output').write_text('')
                (self.root / 'calls').write_text('')
                name = self.publish(target=target)
                result = self.install('v2.2.1', RUNNER_ARCH=arch)
                self.assertEqual(result.returncode, 0, result.stderr)
                outputs = self.outputs()
                self.assertEqual(outputs['version'], '2.2.1')
                self.assertEqual(outputs['target'], target)
                executable = Path(outputs['executable'])
                self.assertEqual(executable.parent, Path(outputs['bin-dir']))
                self.assertTrue(executable.is_relative_to(self.runner_temp))
                self.assertEqual((self.root / 'path').read_text(), outputs['bin-dir'] + '\n')
                self.assertEqual((self.root / 'env').read_text(), '')
                calls = self.gh_calls()
                # The trusted root is fetched while the assets download, so
                # either may be logged first; no .sha256 sidecar is downloaded.
                self.assertCountEqual(calls[:2], [
                    ['release', 'download', 'v2.2.1', '--repo', 'RuiCostafrg/typescript-crap',
                     '--pattern', name, '--dir', str(executable.parents[2] / 'download'),
                     '--clobber'],
                    ['attestation', 'trusted-root']])
                self.assertEqual(calls[2:], [
                    ['attestation', 'verify', str(executable.parents[2] / 'download' / name),
                     '--repo', 'RuiCostafrg/typescript-crap', '--cert-identity', IDENTITY,
                     '--source-ref', 'refs/tags/v2.2.1', '--deny-self-hosted-runners',
                     '--custom-trusted-root', str(executable.parents[2] / 'trusted-root.jsonl'),
                     '--format', 'json', '--jq', '.[].verificationResult.statement.subject[] | '
                     f'select(.name == "{name}") | .digest.sha256']])
                self.assertFalse(list(executable.parents[2].glob('download/*.sha256')))

    def gh_calls(self):
        return [json.loads(line) for line in (self.root / 'calls').read_text().splitlines()]

    def test_platform_selection(self):
        cases = [('macOS', 'ARM64', 'aarch64-apple-darwin'), ('macOS', 'X64', 'x86_64-apple-darwin')]
        for runner_os, arch, target in cases:
            with self.subTest(runner_os=runner_os, arch=arch):
                (self.root / 'output').write_text('')
                self.publish(target=target)
                result = self.install(RUNNER_OS=runner_os, RUNNER_ARCH=arch)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.outputs()['target'], target)
        for runner_os, arch in [('Windows', 'ARM64'), ('Linux', 'ARM'), ('Linux', 'X86'), ('', '')]:
            with self.subTest(unsupported=f'{runner_os}/{arch}'):
                (self.root / 'path').write_text('')
                (self.root / 'output').write_text('')
                self.assert_rejected(self.install(RUNNER_OS=runner_os, RUNNER_ARCH=arch),
                                     'no ts-crap release build')

    def test_checksums_paths_containing_backslashes(self):
        # Windows RUNNER_TEMP is D:\\a\\_temp; GNU sha256sum escapes such paths.
        temp = self.root / 'a\\_temp'
        temp.mkdir()
        self.publish()
        result = self.install(RUNNER_TEMP=str(temp))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(Path(self.outputs()['executable']).is_relative_to(temp))

    def test_windows_installs_the_zip_and_reports_native_paths(self):
        (self.bin / 'cygpath').write_text('#!/bin/sh\n[ "$1" = -w ] && printf "W:%s\\n" "$2"\n')
        (self.bin / 'cygpath').chmod(0o755)
        # Windows images may lack unzip; only the system bsdtar is guaranteed.
        (self.bin / 'unzip').write_text('#!/bin/sh\nexit 127\n')
        (self.bin / 'unzip').chmod(0o755)
        system32 = self.root / 'Windows/System32'
        system32.mkdir(parents=True)
        (system32 / 'tar.exe').write_text(
            f'#!{sys.executable}\n'
            'import sys, zipfile\n'
            'extract, archive, directory, target = sys.argv[1:]\n'
            "assert (extract, directory) == ('-xf', '-C')\n"
            "zipfile.ZipFile(archive.removeprefix('W:')).extractall(target.removeprefix('W:'))\n"
            "import pathlib\n"
            "for path in pathlib.Path(target.removeprefix('W:')).rglob('*.exe'): path.chmod(0o755)\n")
        (system32 / 'tar.exe').chmod(0o755)
        target = 'x86_64-pc-windows-msvc'
        name = f'ts-crap-{target}.zip'
        executable = FAKE_TS_CRAP.replace('REPORTED', '2.2.1').encode()
        self.publish(target=target, archive=executable_zip(
            [('ts-crap.exe', executable), ('LICENSE', b'MIT')]))
        release = self.releases / 'v2.2.1'
        (release / f'ts-crap-{target}.tar.xz').rename(release / name)
        (release / f'ts-crap-{target}.tar.xz.sha256').unlink()
        raw = (release / name).read_bytes()
        (release / f'{name}.sha256').write_text(f'{hashlib.sha256(raw).hexdigest()} *{name}\n')
        self.attest(release)
        result = self.install(RUNNER_OS='Windows', TS_CRAP_ACTION_HELPERS='true',
                              SYSTEMROOT=str(self.root / 'Windows').replace('/', '\\'))
        self.assertEqual(result.returncode, 0, result.stderr)
        outputs = self.outputs()
        self.assertEqual(outputs['target'], target)
        self.assertTrue(outputs['executable'].startswith('W:'))
        self.assertTrue(outputs['executable'].endswith('/tool/ts-crap.exe'))
        self.assertEqual((self.root / 'path').read_text(), outputs['bin-dir'] + '\n')
        self.assertTrue(outputs['bin-dir'].startswith('W:'))
        self.assertEqual((self.root / 'env').read_text(), f"TS_CRAP_HELPERS={outputs['helpers-dir']}\n")
        self.assertTrue(outputs['helpers-dir'].startswith('W:'))

    def test_requires_the_github_cli(self):
        empty = self.root / 'no-tools'
        empty.mkdir()
        self.assert_rejected(self.install(PATH=str(empty)), 'GitHub CLI (gh) is required')

    def test_installs_matching_helpers_when_requested(self):
        self.publish()
        result = self.install(TS_CRAP_ACTION_HELPERS='true')
        self.assertEqual(result.returncode, 0, result.stderr)
        helpers = self.outputs()['helpers-dir']
        self.assertTrue((Path(helpers) / 'coverage.mjs').is_file())
        self.assertEqual((self.root / 'env').read_text(), f'TS_CRAP_HELPERS={helpers}\n')
        calls = self.gh_calls()
        self.assertEqual(calls.count(['attestation', 'trusted-root']), 1)
        downloads = [call for call in calls if call[:2] == ['release', 'download']]
        self.assertEqual(len(downloads), 1)
        self.assertFalse(any('sha256' in argument for argument in downloads[0]))
        attested = [call[2] for call in calls if call[:2] == ['attestation', 'verify']]
        self.assertEqual(sorted(Path(path).name for path in attested),
                         ['ts-crap-coverage-helpers.zip', 'ts-crap-x86_64-unknown-linux-musl.tar.xz'])
        # Each asset is checked against the digest attested under its own name.
        for call in calls:
            if call[:2] != ['attestation', 'verify']:
                continue
            asset = Path(call[2]).name
            self.assertEqual(call[call.index('--format') + 1], 'json')
            self.assertEqual(call[call.index('--jq') + 1],
                             '.[].verificationResult.statement.subject[] | '
                             f'select(.name == "{asset}") | .digest.sha256')
            for flag in ['--repo', '--cert-identity', '--source-ref', '--deny-self-hosted-runners',
                         '--custom-trusted-root']:
                self.assertIn(flag, call)

    def test_retries_transient_download_failures(self):
        failures = self.root / 'failures'
        failures.write_text('2')
        self.publish()
        result = self.install(GH_DOWNLOAD_FAILURES=str(failures))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('HTTP 500', result.stderr)
        self.assertEqual(len([c for c in self.gh_calls() if c[:2] == ['release', 'download']]), 3)

    def test_gives_up_after_three_download_failures(self):
        failures = self.root / 'failures'
        failures.write_text('3')
        self.publish()
        self.assert_rejected(self.install(GH_DOWNLOAD_FAILURES=str(failures)), 'could not download')
        self.assertEqual(len([c for c in self.gh_calls() if c[:2] == ['release', 'download']]), 3)

    def download_calls(self):
        return len([c for c in self.gh_calls() if c[:2] == ['release', 'download']])

    def test_retries_a_missing_release_but_not_a_missing_asset(self):
        # gh reports "release not found" when a transient error hits its
        # published lookup and the draft lookup finds nothing, so retry it.
        self.assert_rejected(self.install('2.99.0'), 'could not download')
        self.assertEqual(self.download_calls(), 3)
        (self.root / 'calls').write_text('')
        self.publish(target='aarch64-apple-darwin', helpers=False)
        result = self.install()
        self.assert_rejected(result, 'could not download')
        self.assertIn('no assets match', result.stderr)
        self.assertEqual(self.download_calls(), 1)

    def test_retries_only_transient_http_errors(self):
        for error, calls in [('HTTP 401: Bad credentials', 1), ('HTTP 403: Forbidden', 1),
                             ('HTTP 404: Not Found', 1), ('HTTP 429: Too Many Requests', 3),
                             ('HTTP 408: Request Timeout', 3), ('HTTP 502: Bad Gateway', 3),
                             ('connection reset by peer', 3)]:
            with self.subTest(error=error):
                (self.root / 'calls').write_text('')
                failures = self.root / 'failures'
                failures.write_text('3')
                self.publish()
                result = self.install(GH_DOWNLOAD_FAILURES=str(failures), GH_DOWNLOAD_ERROR=error)
                self.assert_rejected(result, 'could not download')
                self.assertEqual(self.download_calls(), calls)

    def test_rejects_a_missing_or_empty_trusted_root_before_verifying(self):
        for variable, message in [('GH_NO_TRUSTED_ROOT', 'could not fetch the Sigstore trusted root'),
                                  ('GH_EMPTY_TRUSTED_ROOT', 'the Sigstore trusted root is empty')]:
            with self.subTest(variable=variable):
                (self.root / 'calls').write_text('')
                self.publish()
                self.assert_rejected(self.install(**{variable: '1'}), message)
                self.assertFalse([c for c in self.gh_calls() if c[:2] == ['attestation', 'verify']])
                self.assert_nothing_ran()
        # gh's own error is still shown, after the download's output.
        self.assertIn('tuf refresh failed', self.install(GH_NO_TRUSTED_ROOT='1').stderr)

    def assert_nothing_ran(self):
        # Nothing was extracted and the downloaded binary never executed.
        self.assertFalse((self.root / 'scan-calls.token').exists())
        self.assertEqual(list(self.runner_temp.glob('ts-crap-action.*/tool/*')), [])

    def test_fetches_the_trusted_root_while_the_assets_download(self):
        # The fake download fails unless the trusted-root fetch has started.
        marks = self.root / 'marks'
        marks.mkdir()
        self.publish()
        result = self.install(GH_MARKS=str(marks), GH_REQUIRE_OVERLAP='1')
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_retries_the_download_while_the_trusted_root_is_fetched(self):
        marks = self.root / 'marks'
        marks.mkdir()
        failures = self.root / 'failures'
        failures.write_text('1')
        self.publish()
        result = self.install(GH_MARKS=str(marks), GH_REQUIRE_OVERLAP='1', GH_TRUSTED_ROOT_DELAY='0.5',
                              GH_DOWNLOAD_FAILURES=str(failures))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('HTTP 500', result.stderr)
        self.assertEqual(self.download_calls(), 2)
        self.assertEqual(self.gh_calls().count(['attestation', 'trusted-root']), 1)

    def test_a_failed_download_waits_for_the_background_trusted_root(self):
        # The script must not exit while gh is still writing its TUF cache. A
        # missing asset fails the download at once, while the root is slow.
        marks = self.root / 'marks'
        marks.mkdir()
        self.publish(target='aarch64-apple-darwin', helpers=False)
        self.assert_rejected(self.install(GH_MARKS=str(marks), GH_TRUSTED_ROOT_DELAY='2'),
                             'could not download')
        self.assertTrue((marks / 'root-finished').exists())
        self.assertFalse([c for c in self.gh_calls() if c[:2] == ['attestation', 'verify']])

    def test_a_missing_asset_rejects_the_install_before_any_verification(self):
        self.publish(helpers=False)
        result = self.install(TS_CRAP_ACTION_HELPERS='true')
        self.assert_rejected(result, 'has no ts-crap-coverage-helpers.zip')
        self.assertFalse([c for c in self.gh_calls() if c[:2] == ['attestation', 'verify']])

    def test_any_unattested_asset_rejects_the_install(self):
        name = 'ts-crap-x86_64-unknown-linux-musl.tar.xz'
        for unattested in [name, 'ts-crap-coverage-helpers.zip',
                           f'{name} ts-crap-coverage-helpers.zip']:
            with self.subTest(unattested=unattested):
                self.publish()
                result = self.install(TS_CRAP_ACTION_HELPERS='true', GH_UNATTESTED=unattested)
                self.assert_rejected(result, 'build provenance verification failed for')
                for asset in unattested.split():
                    self.assertIn(asset, result.stderr)
                self.assertEqual((self.root / 'env').read_text(), '')
                self.assert_nothing_ran()

    def test_rejects_unpinned_malformed_and_unsupported_versions(self):
        for version in ['', 'latest', '2.2', 'v', '2.2.1 ', '2.2.1;id', '$(id)', '2.2.1+build',
                        '2.2.0', '2.1.9', '1.9.9', '2.2.1-rc.1', '0.10.0']:
            with self.subTest(version=version):
                self.assert_rejected(self.install(version), 'version')
        self.assertEqual((self.root / 'calls').read_text(), '')

    def test_accepts_newer_versions_and_prereleases(self):
        for version in ['2.2.2', '2.3.0-rc.1', '2.10.0', '3.0.0', '10.0.0']:
            with self.subTest(version=version):
                (self.root / 'output').write_text('')
                self.publish(version=version, helpers=False)
                result = self.install(version)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.outputs()['version'], version)

    def test_rejects_unattested_assets(self):
        self.publish()
        for asset in ['ts-crap-x86_64-unknown-linux-musl.tar.xz', 'ts-crap-coverage-helpers.zip']:
            with self.subTest(asset=asset):
                self.assert_rejected(self.install(TS_CRAP_ACTION_HELPERS='true', GH_UNATTESTED=asset),
                                     f'build provenance verification failed for {asset}')

    def test_ignores_the_unsigned_checksum_sidecar(self):
        # The attested digest replaces the sidecar; a broken sidecar is not read.
        self.publish(checksum='not a checksum\n')
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(list(self.runner_temp.glob('ts-crap-action.*/download/*.sha256')))

    def test_rejects_a_tampered_archive(self):
        # Changed bytes match no attestation, so gh itself rejects them.
        name = self.publish()
        release = self.releases / 'v2.2.1'
        (release / name).write_bytes((release / name).read_bytes() + b'tampered')
        self.assert_rejected(self.install(), f'build provenance verification failed for {name}')
        self.assert_nothing_ran()

    def test_rejects_another_attested_asset_in_place_of_the_archive(self):
        # The aarch64 archive is attested too, but not under the x86_64 name,
        # so selecting by name yields no digest for the downloaded file.
        other = self.publish(target='aarch64-unknown-linux-musl')
        release = self.releases / 'v2.2.1'
        name = 'ts-crap-x86_64-unknown-linux-musl.tar.xz'
        (release / name).write_bytes((release / other).read_bytes())
        attestations = json.loads((release / 'attestations.json').read_text())
        attestations[0] = [s for s in attestations[0] if s['name'] != name]
        (release / 'attestations.json').write_text(json.dumps(attestations))
        result = self.install()
        self.assert_rejected(result, f'the verified attestation records no digest for {name}')
        self.assert_nothing_ran()

    def test_rejects_an_attestation_that_records_another_digest_for_the_asset(self):
        name = 'ts-crap-x86_64-unknown-linux-musl.tar.xz'
        wrong = {'name': name, 'digest': {'sha256': 'f' * 64}}

        def renamed(subjects):
            # The file's digest is attested under another name, and the asset's
            # own name carries a different digest.
            return [[{**s, 'name': 'other.tar.xz'} if s['name'] == name else s for s in subjects] + [wrong]]

        self.publish(attest=renamed)
        result = self.install()
        self.assert_rejected(
            result, f'SHA-256 of {name} does not match the digest its attestation records')
        self.assert_nothing_ran()

    def test_rejects_when_one_of_several_named_digests_differs(self):
        name = 'ts-crap-x86_64-unknown-linux-musl.tar.xz'
        wrong = {'name': name, 'digest': {'sha256': 'f' * 64}}

        def second_attestation(subjects):
            # One verified attestation records the right digest, another one
            # records a wrong digest for the same name: all must agree.
            own = [s for s in subjects if s['name'] == name]
            return [subjects, own + [wrong]]

        self.publish(attest=second_attestation)
        result = self.install()
        self.assert_rejected(
            result, f'SHA-256 of {name} does not match the digest its attestation records')
        self.assert_nothing_ran()

    def test_rejects_helpers_attested_under_the_archives_digest(self):
        archive = 'ts-crap-x86_64-unknown-linux-musl.tar.xz'
        helpers = 'ts-crap-coverage-helpers.zip'

        def crossed(subjects):
            # The helpers' own name carries the archive's digest, while their
            # real digest is attested under an unrelated name, so gh's own
            # digest lookup still finds an attestation for the file.
            archive_digest = next(s['digest'] for s in subjects if s['name'] == archive)
            helpers_digest = next(s['digest'] for s in subjects if s['name'] == helpers)
            swapped = [{**s, 'digest': archive_digest} if s['name'] == helpers else s
                       for s in subjects]
            return [swapped + [{'name': 'renamed-helpers.zip', 'digest': helpers_digest}]]

        self.publish(attest=crossed)
        result = self.install(TS_CRAP_ACTION_HELPERS='true')
        self.assert_rejected(
            result, f'SHA-256 of {helpers} does not match the digest its attestation records')
        self.assertEqual((self.root / 'env').read_text(), '')
        self.assert_nothing_ran()

    def test_a_failed_verification_is_fatal_even_after_printing_the_right_digest(self):
        # The record is only read once every gh verification has exited 0.
        name = self.publish()
        self.assert_rejected(self.install(GH_VERIFY_FAIL_AFTER_PRINT='1'),
                             f'build provenance verification failed for {name}')
        self.assert_nothing_ran()

    def test_rejects_blank_attested_output(self):
        name = 'ts-crap-x86_64-unknown-linux-musl.tar.xz'
        none = f'the verified attestation records no digest for {name}'
        mismatch = f'SHA-256 of {name} does not match the digest its attestation records'
        # Blank lines are skipped, so they never count as a recorded digest; a
        # whitespace-only line is not blank and cannot equal a digest.
        for raw, message in [('', none), ('\n', none), ('\r\n\r\n', none), ('   \n', mismatch)]:
            with self.subTest(raw=raw):
                self.publish()
                self.assert_rejected(self.install(GH_ATTEST_RAW=raw), message)
                self.assert_nothing_ran()

    def test_tolerates_crlf_in_the_attested_digests(self):
        self.publish()
        result = self.install(GH_ATTEST_CRLF='1', TS_CRAP_ACTION_HELPERS='true')
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_rejects_missing_assets_and_releases(self):
        self.assert_rejected(self.install('2.9.9'), 'could not download v2.9.9')
        self.publish(target='aarch64-apple-darwin')
        # Real gh fails when no pattern matches; a partial match is caught later.
        self.assert_rejected(self.install(), 'could not download v2.2.1')
        (self.root / 'calls').write_text('')
        self.assert_rejected(self.install(TS_CRAP_ACTION_HELPERS='true'),
                             'has no ts-crap-x86_64-unknown-linux-musl.tar.xz')
        self.assertFalse([c for c in self.gh_calls() if c[:2] == ['attestation', 'verify']])

    def test_rejects_wrong_or_ambiguous_executables(self):
        self.publish(reported='2.2.0')
        self.assert_rejected(self.install(), "reports 'ts-crap 2.2.0'")
        executable = FAKE_TS_CRAP.replace('REPORTED', '2.2.1').encode()
        self.publish(archive=tar_xz([('a/ts-crap', executable), ('b/ts-crap', executable)]))
        self.assert_rejected(self.install(), 'found 2')
        self.publish(archive=tar_xz([('a/README.md', b'no binary')]))
        self.assert_rejected(self.install(), 'found 0')

    def scan(self, args='', sarif='false', version='2.2.1', **variables):
        self.publish(version)
        installed = self.install(version)
        self.assertEqual(installed.returncode, 0, installed.stderr)
        outputs = self.outputs()
        (self.root / 'output').write_text('')
        # Like action.yml, which passes the install step's version output.
        variables.setdefault('TS_CRAP_ACTION_INSTALLED_VERSION', outputs['version'])
        return self.run_script(SCAN, TS_CRAP_ACTION_EXECUTABLE=outputs['executable'],
                               TS_CRAP_ACTION_ARGS=args, TS_CRAP_ACTION_SARIF=sarif, **variables)

    def summary_scan(self, args='', sarif='false', version='4.1.0', report=None, **variables):
        summary = self.root / 'step summary.md'
        summary.write_text('')
        variables = {'TS_CRAP_ACTION_JOB_SUMMARY': 'true', 'GITHUB_STEP_SUMMARY': str(summary),
                     'JSON_REPORT': json.dumps(report if report is not None else json_report()),
                     **variables}
        result = self.scan(args, sarif, version, **variables)
        return result, summary.read_text()

    def summary_report_path(self, call):
        index = call.index('--report')
        self.assertTrue(call[index + 1].startswith('json='), call)
        path = Path(call[index + 1].removeprefix('json='))
        self.assertTrue(path.is_relative_to(self.runner_temp), path)
        return path

    def test_job_summary_comes_from_a_json_report_of_the_same_scan(self):
        result, summary = self.summary_scan('--threshold\n5\n--\nsrc', report=FAILED_REPORT, TEXT_STATUS='1')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.outputs(), {'exit-code': '1'})
        [call] = self.scan_calls()
        path = self.summary_report_path(call)
        self.assertEqual(call, ['--report', f'json={path}', '--threshold', '5', '--', 'src'])
        self.assertEqual(summary, SUMMARY_FAILED)

    def test_sarif_scan_adds_the_summary_report_after_the_sarif_options(self):
        result, summary = self.summary_scan('--threshold\n5', 'true', report=FAILED_REPORT, SARIF_STATUS='1')
        self.assertEqual(result.returncode, 0, result.stderr)
        [call] = self.scan_calls()
        path = self.summary_report_path(call)
        self.assertEqual(call, ['--format', 'sarif', '--output', self.outputs()['sarif-file'],
                                '--report', f'json={path}', '--threshold', '5'])
        self.assertEqual(summary, SUMMARY_FAILED)

    def test_job_summary_needs_a_release_with_report_support_and_can_be_disabled(self):
        for version, variables in [('4.0.0', {}), ('3.9.9', {}), ('4.1.0', {'TS_CRAP_ACTION_JOB_SUMMARY': 'false'}),
                                   ('4.1.0', {'GITHUB_STEP_SUMMARY': ''})]:
            with self.subTest(version=version, variables=variables):
                (self.root / 'scan-calls').write_text('')
                result, summary = self.summary_scan('--threshold\n5', version=version, **variables)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.scan_calls(), [['--threshold', '5']])
                self.assertEqual(summary, '')
        for version in ['4.1.0', '4.10.2', '5.0.0', '4.1.0-rc.1']:
            with self.subTest(version=version):
                (self.root / 'scan-calls').write_text('')
                result, summary = self.summary_scan(version=version)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.scan_calls()[0][0], '--report')
                self.assertTrue(summary.startswith('## ts-crap: CRAP gate passed'), summary)

    def test_job_summary_input_must_be_a_boolean(self):
        result = self.scan(TS_CRAP_ACTION_JOB_SUMMARY='yes')
        self.assertEqual(result.returncode, 2)
        self.assertIn('job-summary must be true or false', result.stderr)
        self.assertEqual(self.outputs(), {'exit-code': '2'})

    def test_job_summary_setup_failure_warns_and_still_scans(self):
        result, summary = self.summary_scan('--threshold\n5', RUNNER_TEMP=str(self.root / 'missing'))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('::warning title=ts-crap scan::could not create a temporary directory', result.stdout)
        self.assertEqual(self.scan_calls(), [['--threshold', '5']])
        self.assertEqual(self.outputs(), {'exit-code': '0'})
        self.assertEqual(summary, '')

    def test_job_summary_reports_a_scan_that_wrote_no_report(self):
        summary = self.root / 'step summary.md'
        summary.write_text('previous step\n')
        result = self.scan(version='4.1.0', TEXT_STATUS='2', TS_CRAP_ACTION_JOB_SUMMARY='true',
                           GITHUB_STEP_SUMMARY=str(summary))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(summary.read_text(), 'previous step\n## ts-crap: no report\n\n'
                         'The scan exited with 2 without writing a report; see the job log.\n\n')

    def scan_calls(self):
        text = (self.root / 'scan-calls').read_text()
        return [call.splitlines() for call in text.split('---\n') if call]

    def test_scan_passes_one_argument_per_line_without_shell_evaluation(self):
        result = self.scan('--root\r\nsrc dir/$(id)\n\n  \n--threshold\n15\n')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.scan_calls(), [['--root', 'src dir/$(id)', '--threshold', '15']])
        self.assertEqual(self.outputs(), {'exit-code': '0'})

    def test_scan_without_arguments_scans_the_project(self):
        result = self.scan()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / 'scan-calls').read_text(), '---\n')

    def test_sarif_scan_runs_once_and_records_gate_status(self):
        for status, expected in [('0', '0'), ('1', '1'), ('2', '2'), ('3', '2')]:
            with self.subTest(status=status):
                (self.root / 'scan-calls').write_text('')
                result = self.scan('--threshold\n5', 'true', SARIF_STATUS=status)
                self.assertEqual(result.returncode, 0, result.stderr)
                outputs = self.outputs()
                self.assertEqual(outputs['exit-code'], expected)
                report = Path(outputs['sarif-file'])
                self.assertTrue(report.is_file())
                self.assertTrue(report.is_relative_to(self.runner_temp))
                self.assertEqual(self.scan_calls(), [
                    ['--format', 'sarif', '--output', str(report), '--threshold', '5']])

    def test_sarif_scan_prints_a_readable_summary(self):
        result = self.scan('--threshold\n5', 'true', SARIF_STATUS='1', SARIF_REPORT=SARIF_WITH_RESULT)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('src/pricing.mts:1: discount has CRAP 12.000 (threshold 5)\n1 SARIF result(s)', result.stdout)

    def test_sarif_options_go_before_user_arguments_and_respect_the_separator(self):
        result = self.scan('--threshold\n5\n--\n--output\n-o dir', 'true')
        self.assertEqual(result.returncode, 0, result.stderr)
        report = self.outputs()['sarif-file']
        self.assertEqual(self.scan_calls(), [
            ['--format', 'sarif', '--output', report, '--threshold', '5', '--', '--output', '-o dir']])

    def test_sarif_scan_passes_additional_reports_to_the_same_run(self):
        result = self.scan('--report=html=crap.html\n--report\njson=crap.json', 'true')
        self.assertEqual(result.returncode, 0, result.stderr)
        report = self.outputs()['sarif-file']
        self.assertEqual(self.scan_calls(), [
            ['--format', 'sarif', '--output', report, '--report=html=crap.html', '--report', 'json=crap.json']])

    def test_paths_containing_option_words_are_single_arguments(self):
        result = self.scan('src/my --output dir', 'true')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.scan_calls()[0][-1], 'src/my --output dir')

    def test_scan_rejects_conflicting_report_and_display_arguments(self):
        for argument, message in [('--format', 'do not pass'), ('--format=json', 'do not pass'),
                                  ('--output', 'do not pass'), ('--output=x', 'do not pass'),
                                  ('-o', 'do not pass'), ('-ox', 'do not pass'),
                                  ('--only-failing', 'is not supported when sarif is true'),
                                  ('--sort=crap', 'is not supported when sarif is true'),
                                  ('--sort', 'is not supported when sarif is true'),
                                  ('--top', 'is not supported when sarif is true')]:
            with self.subTest(argument=argument):
                (self.root / 'scan-calls').write_text('')
                result = self.scan(f'{argument}\nvalue', 'true')
                self.assertEqual(result.returncode, 2)
                self.assertIn(message, result.stderr)
                self.assertEqual(self.scan_calls(), [])
        for argument in ['--format\njson', '--only-failing\n--top\n3']:
            with self.subTest(text_mode=argument):
                result = self.scan(argument, 'false')
                self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.scan(sarif='yes').returncode, 2)

    def test_rejects_invalid_or_inconsistent_report_inputs_before_installing(self):
        self.publish()
        for variables, message in [
                ({'TS_CRAP_ACTION_HELPERS': 'yes'}, 'helpers must be true or false'),
                ({'TS_CRAP_ACTION_SCAN': 'True'}, 'scan must be true or false'),
                ({'TS_CRAP_ACTION_SARIF': '1'}, 'sarif must be true or false'),
                ({'TS_CRAP_ACTION_UPLOAD': 'on'}, 'upload-sarif must be true or false'),
                ({'TS_CRAP_ACTION_JOB_SUMMARY': 'yes'}, 'job-summary must be true or false'),
                ({'TS_CRAP_ACTION_UPLOAD': 'true', 'TS_CRAP_ACTION_SCAN': 'true'},
                 'upload-sarif requires sarif: true'),
                ({'TS_CRAP_ACTION_SARIF': 'true'}, 'sarif requires scan: true'),
                ({'TS_CRAP_ACTION_UPLOAD': 'true', 'TS_CRAP_ACTION_SARIF': 'true'},
                 'sarif requires scan: true')]:
            with self.subTest(variables=variables):
                self.assert_rejected(self.install(**variables), message)
        self.assertEqual(self.gh_calls(), [])
        result = self.install(TS_CRAP_ACTION_SCAN='true', TS_CRAP_ACTION_SARIF='true',
                              TS_CRAP_ACTION_UPLOAD='true')
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_downloaded_binary_never_sees_the_token(self):
        self.publish()
        result = self.install(GH_TOKEN='secret-token', GITHUB_TOKEN='other-token')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / 'scan-calls.token').read_text(), '')

    def test_clears_helpers_exported_by_an_earlier_run_only(self):
        self.publish()
        earlier = str(self.runner_temp / 'ts-crap-action.AbC123/helpers/ts-crap-coverage-helpers')
        for current, cleared in [(earlier, True), ('/opt/my-helpers', False), ('', False)]:
            with self.subTest(current=current):
                (self.root / 'env').write_text('')
                (self.root / 'output').write_text('')
                result = self.install(TS_CRAP_HELPERS=current)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual((self.root / 'env').read_text(), 'TS_CRAP_HELPERS=\n' if cleared else '')

    def test_scan_output_cannot_issue_workflow_commands(self):
        for sarif in ['false', 'true']:
            with self.subTest(sarif=sarif):
                result = self.scan('--threshold\n5', sarif)
                self.assertEqual(result.returncode, 0, result.stderr)
                lines = result.stdout.splitlines()
                start = re.fullmatch(r'::stop-commands::([0-9a-f]{32})', lines[0])
                self.assertIsNotNone(start, lines)
                self.assertIn(f'::{start[1]}::', lines)
                self.assertNotEqual(start[1], '0' * 32)
        first = re.match(r'::stop-commands::(\w+)', self.scan('', 'true').stdout)[1]
        second = re.match(r'::stop-commands::(\w+)', self.scan('', 'true').stdout)[1]
        self.assertNotEqual(first, second)

    def test_validation_errors_are_reported_before_commands_stop(self):
        result = self.scan('--top\n3', 'true')
        self.assertEqual(result.returncode, 2)
        self.assertEqual(self.outputs(), {'exit-code': '2'})
        self.assertNotIn('stop-commands', result.stdout + result.stderr)
        self.assertIn('::error title=ts-crap scan::', result.stderr)

    def test_sarif_paths_are_made_relative_to_the_checkout(self):
        workspace = self.root / 'checkout'
        (workspace / 'packages' / 'shop').mkdir(parents=True)
        for args, prefix in [('--root\npackages/shop', 'packages/shop/'),
                             ('--root=packages/shop', 'packages/shop/'),
                             ('--threshold\n5', ''),
                             ('--root\npackages/shop\n--\n--root\nignored', 'packages/shop/')]:
            with self.subTest(args=args):
                result = self.scan(args, 'true', SARIF_REPORT=SARIF_WITH_RESULT,
                                   GITHUB_WORKSPACE=str(workspace), WORKDIR=str(workspace))
                self.assertEqual(result.returncode, 0, result.stderr)
                report = json.loads(Path(self.outputs()['sarif-file']).read_text())
                location = report['runs'][0]['results'][0]['locations'][0]['physicalLocation']
                self.assertEqual(location['artifactLocation']['uri'], f'{prefix}src/pricing.mts')
                self.assertIn(f'{prefix}src/pricing.mts:1: discount has CRAP', result.stdout)
                self.assertNotIn('::warning', result.stdout)

    def test_sarif_prefix_is_percent_encoded_like_the_reported_uri(self):
        workspace = self.root / 'checkout'
        (workspace / 'packages' / 'shop#1 ü').mkdir(parents=True)
        report = SARIF_WITH_RESULT.replace('"src/pricing.mts"', '"sub%20dir/a%20b%23c.mts"')
        result = self.scan('--root\npackages/shop#1 ü', 'true', SARIF_REPORT=report,
                           GITHUB_WORKSPACE=str(workspace), WORKDIR=str(workspace))
        self.assertEqual(result.returncode, 0, result.stderr)
        rewritten = json.loads(Path(self.outputs()['sarif-file']).read_text())
        self.assertEqual(rewritten['runs'][0]['results'][0]['locations'][0]['physicalLocation']
                         ['artifactLocation']['uri'], 'packages/shop%231%20%C3%BC/sub%20dir/a%20b%23c.mts')
        self.assertIn('packages/shop#1 ü/sub dir/a b#c.mts:1: discount has CRAP', result.stdout)

    def test_sarif_paths_outside_the_checkout_are_left_with_a_warning(self):
        workspace = self.root / 'checkout'
        workspace.mkdir()
        result = self.scan('--root\n..', 'true', SARIF_REPORT=SARIF_WITH_RESULT,
                           GITHUB_WORKSPACE=str(workspace), WORKDIR=str(workspace))
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(Path(self.outputs()['sarif-file']).read_text())
        self.assertEqual(report['runs'][0]['results'][0]['locations'][0]['physicalLocation']
                         ['artifactLocation']['uri'], 'src/pricing.mts')
        token = re.match(r'::stop-commands::(\w+)', result.stdout)[1]
        after = result.stdout.split(f'::{token}::', 1)[1]
        self.assertIn('::warning title=ts-crap scan::scan root .. is outside the checkout', after)

    def test_summary_handles_results_without_locations_and_multiline_messages(self):
        report = ('{"version":"2.1.0","runs":[{"results":['
                  '{"ruleId":"TSCRAP002","message":{"text":"coverage is missing\\nfor 3 functions"}},'
                  '{"message":{"text":"no region"},"locations":[{"physicalLocation":'
                  '{"artifactLocation":{"uri":"a.ts"}}}]}]}]}')
        result = self.scan('', 'true', SARIF_STATUS='1', SARIF_REPORT=report)
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        self.assertEqual(lines[1:4], ['coverage is missing\\nfor 3 functions', 'a.ts: no region', '2 SARIF result(s)'])
        self.assertEqual(self.outputs()['exit-code'], '1')
        self.assertNotIn('Traceback', result.stdout + result.stderr)

    def test_summary_escapes_control_characters_and_keeps_spaces(self):
        report = SARIF_WITH_RESULT.replace('"src/pricing.mts"', '"my%20%20dir/a%09b%1B%5B31m.ts"').replace(
            'discount has CRAP', 'disc\\u001b]0;x\\u0007ount  has\\rCRAP')
        result = self.scan('', 'true', SARIF_REPORT=report)
        self.assertEqual(result.returncode, 0, result.stderr)
        line = result.stdout.splitlines()[1]
        self.assertEqual(line, 'my  dir/a\\tb\\x1b[31m.ts:1: disc\\x1b]0;x\\x07ount  has\\rCRAP 12.000 (threshold 5)')
        self.assertNotIn('\x1b', result.stdout)

    def test_summary_prints_non_ascii_names_in_utf8_mode(self):
        self.assertIn('python3 -I -X utf8 "$helper"', SCAN.read_text())
        report = SARIF_WITH_RESULT.replace('"src/pricing.mts"', '"src/%E6%B1%89.ts"')
        result = self.scan('', 'true', SARIF_REPORT=report)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('src/汉.ts:1: discount has CRAP', result.stdout)
        self.assertNotIn('::warning', result.stdout)

    def test_rejects_explicitly_empty_boolean_inputs(self):
        for name, variable in [('helpers', 'TS_CRAP_ACTION_HELPERS'), ('scan', 'TS_CRAP_ACTION_SCAN'),
                               ('sarif', 'TS_CRAP_ACTION_SARIF'), ('upload-sarif', 'TS_CRAP_ACTION_UPLOAD'),
                               ('job-summary', 'TS_CRAP_ACTION_JOB_SUMMARY')]:
            with self.subTest(name=name):
                self.assert_rejected(self.install(**{variable: ''}), f'{name} must be true or false')

    def test_action_metadata_pins_actions_and_never_interpolates_inputs_into_scripts(self):
        metadata = (ROOT / 'action.yml').read_text()
        for line in metadata.splitlines():
            if 'uses:' in line and not line.lstrip().startswith('#'):
                self.assertRegex(line, r'uses: [\w./-]+@[0-9a-f]{40} # v')
        for block in metadata.split('      run: ')[1:]:
            script = block.split('\n    - ', 1)[0]
            self.assertNotIn('${{', script)



class JobSummary(unittest.TestCase):
    def render(self, report, status='1'):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'report.json'
            path.write_text(json.dumps(report), encoding='utf-8')
            summary = Path(directory) / 'summary.md'
            result = subprocess.run([sys.executable, '-I', str(SUMMARY), str(path), status, str(summary)],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, '')
            return summary.read_text(encoding='utf-8')

    def test_passing_report_has_totals_and_no_failure_table(self):
        self.assertEqual(self.render(json_report([function('ok', 2.0, failed=False)], threshold=30.5,
                                                 files_missing_coverage=1, functions_missing_coverage=3)),
                         '## ts-crap: CRAP gate passed :white_check_mark:\n\n'
                         '| Threshold | Files | Functions | Failing | Missing coverage |\n'
                         '| ---: | ---: | ---: | ---: | --- |\n'
                         '| 30.5 | 2 | 1 | 0 | 1 file, 3 functions |\n\n')

    def test_untrusted_names_render_literally_as_code(self):
        cases = [
            ('<img src=x onerror=alert(1)> [l](https://e.test) _y_ *z* &amp;',
             '`<img src=x onerror=alert(1)> [l](https://e.test) _y_ *z* &amp;`'),
            ('a|b', '`a\\|b`'),
            ('x`y``z', '```x`y``z```'),
            ('`edge`', '`` `edge` ``'),
            ('line\nbreak\x1b\u202eevil\u2066\u200b\ud800', '`line\ufffdbreak\ufffd\ufffdevil\ufffd\ufffd\ufffd`'),
            ('汉字 ü', '`汉字 ü`'),
        ]
        for name, expected in cases:
            with self.subTest(name=name):
                summary = self.render(json_report([function(name, 9.0, path='www.e.test/a.ts')], failed=True))
                row = summary.splitlines()[-2]
                self.assertEqual(row, f'| {expected} | `www.e.test/a.ts`:1 | 3 | 50.0% | 9.000 |')

    def test_threshold_is_shown_exactly(self):
        for threshold, shown in [(30.0, '30'), (12.5, '12.5'), (12.3456789, '12.3456789'), (1e-7, '1e-07')]:
            with self.subTest(threshold=threshold):
                summary = self.render(json_report(threshold=threshold))
                self.assertIn(f'\n| {shown} | 2 | 0 | 0 |', summary)

    def test_failing_functions_are_ordered_by_crap_and_limited_to_twenty(self):
        functions = [function(f'f{index:02}', 6.0 + index, line=index) for index in range(25)]
        functions.append(function('tie', 30.0, path='src/b.ts', line=2))
        functions.append(function('ok', 1.0, failed=False))
        summary = self.render(json_report(functions, failed=True))
        self.assertIn('### Failing functions (20 of 26, highest CRAP first)', summary)
        rows = [line for line in summary.splitlines() if line.startswith('| `f') or line.startswith('| `tie')]
        self.assertEqual([row.split(' | ')[0][3:-1] for row in rows],
                         ['f24', 'tie'] + [f'f{index:02}' for index in range(23, 5, -1)])
        self.assertTrue(summary.endswith('\n\n6 more failing functions in the full report.\n\n'), summary)

    def test_incomplete_selection_and_mutation_only_failures_are_called_out(self):
        report = json_report([function('mutated', 2.0, coverage=1.0), function('both', 12.0)],
                             failed=True, completeness_failed=True,
                             syntax_errors=[{'path': 'bad.ts', 'line': 1, 'column': 1, 'message': 'x'}],
                             mutation={'functions': [{'failed': True}, {'failed': True}]})
        summary = self.render(report)
        self.assertIn('\n\n**Incomplete selection:** the completeness gate failed; '
                      '1 file not scored because of syntax errors.\n', summary)
        self.assertIn('| `both` | `src/a.ts`:1 | 3 | 50.0% | 12.000 |', summary)
        self.assertIn('| `mutated` | `src/a.ts`:1 | 3 | 100.0% | 2.000 (mutation) |', summary)
        # Rows without mutation evidence are not marked and do not fail the summary.
        report['mutation'] = {'functions': [{'failed': True}]}
        self.assertIn('| `both` | `src/a.ts`:1 | 3 | 50.0% | 12.000 |', self.render(report))
        report.pop('syntax_errors')
        self.assertIn('**Incomplete selection:** the completeness gate failed.\n', self.render(report))


if __name__ == '__main__':
    unittest.main()
