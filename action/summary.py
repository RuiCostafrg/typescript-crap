"""Write the action's job summary from the scan's JSON report (see action/scan.sh).

The summary shows the gate result, the report totals and the failing
functions with the highest CRAP scores. File and function names come from the
pull request, so every character outside a small safe set is written as an
HTML character reference: the text renders literally and cannot add Markdown,
links, images or HTML to the summary.

Usage: python3 -I summary.py REPORT STATUS SUMMARY_FILE
REPORT may be missing when the scan failed (STATUS 2); the summary then says so.
"""
import json
import math
import string
import sys

TOP = 20
SAFE = frozenset(string.ascii_letters + string.digits + ' ./:-')


def text(value):
    """Render untrusted text literally in Markdown and HTML."""
    out = []
    for char in str(value):
        code = ord(char)
        if char in SAFE:
            out.append(char)
        elif code < 0x20 or 0x7f <= code < 0xa0 or 0xd800 <= code < 0xe000:
            out.append('&#xFFFD;')
        else:
            out.append(f'&#{code};')
    return ''.join(out)


def number(value):
    """Format a JSON number without trailing zeros (30, 12.5)."""
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        return text(value)
    return f'{value:g}' if isinstance(value, float) else str(value)


def lines(report):
    failing = [(index, f) for index, f in enumerate(report['functions']) if f['failed']]
    mutation = (report.get('mutation') or {}).get('functions')
    threshold = report['threshold']
    verdict = 'failed :x:' if report['failed'] else 'passed :white_check_mark:'
    out = [
        f'## ts-crap: CRAP gate {verdict}',
        '',
        '| Threshold | Files | Functions | Failing | Missing coverage |',
        '| ---: | ---: | ---: | ---: | --- |',
        f"| {number(threshold)} | {report['files_scanned']} | {len(report['functions'])} "
        f"| {len(failing)} | {report['files_missing_coverage']} files, "
        f"{report['functions_missing_coverage']} functions |",
    ]
    syntax_errors = report.get('syntax_errors') or []
    if report['completeness_failed']:
        out += ['', '**Incomplete selection:** the completeness gate failed'
                + (f'; {len(syntax_errors)} files were not scored because of syntax errors.'
                   if syntax_errors else '.')]
    if failing:
        failing.sort(key=lambda item: (-item[1]['crap'], item[1]['path'], item[1]['line']))
        out += ['', f'### Failing functions ({min(len(failing), TOP)} of {len(failing)}, '
                    'highest CRAP first)', '',
                '| Function | Location | CC | Coverage | CRAP |',
                '| --- | --- | ---: | ---: | ---: |']
        for index, f in failing[:TOP]:
            crap = f"{f['crap']:.3f}"
            if mutation and mutation[index].get('failed') and f['crap'] <= threshold:
                crap += ' (mutation)'
            out.append(f"| {text(f['name'])} | {text(f['path'])}:{f['line']} "
                       f"| {f['complexity']} | {f['coverage'] * 100:.1f}% | {crap} |")
        if len(failing) > TOP:
            out += ['', f'{len(failing) - TOP} more failing functions are in the full report.']
    return out


def main():
    path, status, summary = sys.argv[1:4]
    try:
        with open(path, encoding='utf-8') as source:
            report = json.load(source)
    except FileNotFoundError:
        output = ['## ts-crap: no report', '',
                  f'The scan exited with {text(status)} without writing a report; see the job log.']
    else:
        output = lines(report)
    with open(summary, 'a', encoding='utf-8') as target:
        target.write('\n'.join(output) + '\n\n')
    return 0


if __name__ == '__main__':
    sys.exit(main())
