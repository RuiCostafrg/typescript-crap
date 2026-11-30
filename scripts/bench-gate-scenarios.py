#!/usr/bin/env python3
"""Measure combined baselines and committed diffs against checked outputs."""

import argparse
import hashlib
import json
import os
import runpy
import subprocess
import tempfile
from pathlib import Path


CORPUS = runpy.run_path(str(Path(__file__).with_name('bench-corpus.py')))


def benchmark_pair(corpus, workspace, commands, runs):
    """Warm both modes, then alternate fresh processes on the same checkout."""
    observations = {label: [] for label in commands}
    labels = list(commands)
    oracle = None
    mismatches = []
    for pair in range(runs + 1):
        for label in labels if pair % 2 == 0 else reversed(labels):
            directory = workspace / f'{pair}-{label}'
            directory.mkdir()
            report = directory / 'report.json'
            scanner, flags = commands[label](directory)
            command = CORPUS['scan_command'](scanner, corpus, report) + flags
            sample = CORPUS['measure_scan'](command, report, 300)
            identity = (sample['exit_status'], sample['report_sha256'])
            if oracle is None:
                oracle = (identity, CORPUS['describe_report'](report))
                if not oracle[1]['functions']:
                    raise RuntimeError('benchmark selected no implemented functions')
            elif identity != oracle[0]:
                mismatches.append({'label': label, 'pair': pair, **sample})
            if pair:
                observations[label].append(sample)
    return {
        'report': oracle[1],
        'exit_status': oracle[0][0],
        'report_sha256': oracle[0][1],
        'mismatches': mismatches,
        'samples': observations,
        'summary': {label: CORPUS['summarize'](samples)
                    for label, samples in observations.items()},
    }


def combined_baseline(scanner, corpus, workspace, runs, selection):
    seed = workspace / 'seed.json'
    report = workspace / 'absolute.json'
    CORPUS['measure_scan'](
        CORPUS['scan_command'](scanner, corpus, report) + ['--write-baseline', str(seed)] + selection,
        report, 300,
    )
    expected = seed.read_bytes()
    if not json.loads(expected)['functions']:
        raise RuntimeError('seed baseline contains no functions')
    compare = ['--baseline', str(seed)]
    result = benchmark_pair(corpus, workspace, {
        'compare': lambda _: (scanner, compare + selection),
        'compare_and_write': lambda directory: (
            scanner, compare + ['--write-baseline', str(directory / 'baseline.json')] + selection,
        ),
    }, runs)
    for generated in workspace.glob('*-compare_and_write/baseline.json'):
        if generated.read_bytes() != expected:
            raise RuntimeError('combined run changed the absolute baseline')
    if len(list(workspace.glob('*-compare_and_write/baseline.json'))) != runs + 1:
        raise RuntimeError('combined run did not write every baseline')
    if seed.read_bytes() != expected:
        raise RuntimeError('combined runs modified the input baseline')
    result['baseline_sha256'] = hashlib.sha256(expected).hexdigest()
    result['baseline_bytes'] = len(expected)
    result['selection'] = selection
    return result


def committed_diff(before, after, corpus, workspace, runs, base):
    base_commit = subprocess.check_output(
        ['git', 'rev-parse', '--verify', '--end-of-options', f'{base}^{{commit}}'],
        cwd=corpus, text=True,
    ).strip()
    flags = ['--diff', base_commit]
    result = benchmark_pair(corpus, workspace, {
        'before': lambda _: (before, flags),
        'after': lambda _: (after, flags),
    }, runs)
    if result['report']['files_scanned'] < 100:
        raise RuntimeError('committed diff must scan at least 100 source files')
    result['base_commit'] = base_commit
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--corpus', type=Path, required=True)
    parser.add_argument('--scanner', type=Path, required=True)
    parser.add_argument('--baseline-path', action='append', default=[])
    parser.add_argument('--baseline-exclude', action='append', default=[])
    parser.add_argument('--before', type=Path)
    parser.add_argument('--after', type=Path)
    parser.add_argument('--diff-base')
    parser.add_argument('--runs', type=int, default=5)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error('--runs must be positive')
    if any((args.before, args.after, args.diff_base)) and not all(
        (args.before, args.after, args.diff_base)
    ):
        parser.error('--before, --after and --diff-base must be supplied together')
    corpus = args.corpus.resolve(strict=True)
    scanner = args.scanner.resolve(strict=True)
    def git(*cmd):
        return subprocess.check_output(['git', *cmd], cwd=corpus, text=True).strip()

    result = {
        'corpus_commit': git('rev-parse', 'HEAD'),
        'scanner_sha256': hashlib.sha256(scanner.read_bytes()).hexdigest(),
        'host': {'cpu': CORPUS['cpu_model'](), 'logical_cpus': os.cpu_count(),
                 'uname': list(os.uname()), 'initial_load': os.getloadavg(),
                 'git': git('--version')},
    }
    with tempfile.TemporaryDirectory(prefix='ts-crap-gate-bench-') as tmp:
        workspace = Path(tmp)
        baseline = workspace / 'baseline'
        baseline.mkdir()
        selection = [token for glob in args.baseline_exclude for token in ('--exclude', glob)]
        result['combined_baseline'] = combined_baseline(
            scanner, corpus, baseline, args.runs, selection + args.baseline_path,
        )
        if args.diff_base:
            diff = workspace / 'diff'
            diff.mkdir()
            before, after = (path.resolve(strict=True) for path in (args.before, args.after))
            result['committed_diff'] = committed_diff(
                before, after, corpus, diff, args.runs, args.diff_base,
            )
            result['committed_diff']['binary_sha256s'] = {
                key: hashlib.sha256(path.read_bytes()).hexdigest()
                for key, path in (('before', before), ('after', after))
            }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')
    if any(result[key]['mismatches'] for key in ('combined_baseline', 'committed_diff')
           if key in result):
        raise SystemExit(f'report or gate exit status changed; see {args.output}')
    for key in ('combined_baseline', 'committed_diff'):
        if key in result:
            print(f"{key}: {result[key]['report']} (gate exit {result[key]['exit_status']})")
            for label, summary in result[key]['summary'].items():
                print(f"  {label}: {summary['wall_s']['median']:.3f}s, "
                      f"{summary['peak_rss_kib']['median']:.0f} KiB peak RSS")


if __name__ == '__main__':
    main()
