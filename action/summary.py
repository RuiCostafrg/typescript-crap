"""Write the action's job summary from the scan's JSON report (see action/scan.sh).

The summary shows the gate result, the report totals and the failing
functions with the highest CRAP scores. File and function names come from the
pull request, so each one is written as a code span: GitHub renders it
literally, without Markdown, HTML, entity decoding or autolinked URLs. Control,
format (including bidirectional) and surrogate characters become U+FFFD.

Usage: python3 -I summary.py REPORT STATUS SUMMARY_FILE
REPORT may be missing when the scan failed (STATUS 2); the summary then says so.
"""
import json
import math
import re
import sys
import unicodedata

TOP = 20


def text(value):
    """Render untrusted text literally inside a Markdown table cell."""
    visible = ''.join('\ufffd' if unicodedata.category(char).startswith('C') else char
                      for char in str(value))
    # A fence longer than any backtick run in the text cannot be closed early;
    # padding keeps a leading or trailing backtick out of the fence. In a table,
    # GitHub splits cells on `|` even inside code spans unless it is escaped.
    fence = '`' * (max((len(run) for run in re.findall('`+', visible)), default=0) + 1)
    padding = ' ' if visible.startswith('`') or visible.endswith('`') else ''
    return f"{fence}{padding}{visible.replace('|', chr(92) + '|')}{padding}{fence}"


def number(value):
    """Format a JSON number exactly, without a trailing .0 (30, 12.5, 12.3456789)."""
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        return text(value)
    rendered = repr(value)
    return rendered[:-2] if rendered.endswith('.0') else rendered


def count(number, noun):
    return f'{number} {noun}' if number == 1 else f'{number} {noun}s'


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
        f"| {len(failing)} | {count(report['files_missing_coverage'], 'file')}, "
        f"{count(report['functions_missing_coverage'], 'function')} |",
    ]
    syntax_errors = report.get('syntax_errors') or []
    if report['completeness_failed']:
        out += ['', '**Incomplete selection:** the completeness gate failed'
                + (f'; {count(len(syntax_errors), "file")} not scored because of syntax errors.'
                   if syntax_errors else '.')]
    if failing:
        failing.sort(key=lambda item: (-item[1]['crap'], item[1]['path'], item[1]['line']))
        out += ['', f'### Failing functions ({min(len(failing), TOP)} of {len(failing)}, '
                    'highest CRAP first)', '',
                '| Function | Location | CC | Coverage | CRAP |',
                '| --- | --- | ---: | ---: | ---: |']
        for index, f in failing[:TOP]:
            crap = f"{f['crap']:.3f}"
            evidence = mutation[index] if mutation and index < len(mutation) else {}
            if evidence.get('failed') and f['crap'] <= threshold:
                crap += ' (mutation)'
            out.append(f"| {text(f['name'])} | {text(f['path'])}:{f['line']} "
                       f"| {f['complexity']} | {f['coverage'] * 100:.1f}% | {crap} |")
        if len(failing) > TOP:
            out += ['', f"{count(len(failing) - TOP, 'more failing function')} in the full report."]
    return out


def main():
    path, status, summary = sys.argv[1:4]
    try:
        with open(path, encoding='utf-8') as source:
            report = json.load(source)
    except FileNotFoundError:
        output = ['## ts-crap: no report', '',
                  f'The scan exited with {status if status.isdigit() else text(status)} without writing a report; see the job log.']
    else:
        output = lines(report)
    with open(summary, 'a', encoding='utf-8') as target:
        target.write('\n'.join(output) + '\n\n')
    return 0


if __name__ == '__main__':
    sys.exit(main())
