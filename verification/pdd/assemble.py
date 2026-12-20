"""Attach the contract to the scanner's own predicate and include its score for replay."""
from pathlib import Path
import re
import sys


def unique(source, pattern):
    matches = re.findall(pattern, source, re.MULTILINE | re.DOTALL)
    if len(matches) != 1:
        sys.exit(f"Expected exactly one match for {pattern!r}, found {len(matches)}")
    return matches[0]


pipeline = Path("src/pipeline.rs").read_text()
mutation = Path("src/mutation.rs").read_text()
# These top-level items end with an unindented brace. Fail on signature drift
# instead of silently applying the contract to a different return type.
signature, body = unique(pipeline, r"^(fn must_wait\([^\n]*\)) -> bool (\{.*?^\})")
parts = {
    "LIMITS": unique(pipeline, r"^struct Limits \{.*?^\}"),
    "WAIT_SIGNATURE": signature,
    "WAIT_BODY": body,
    "CRAP": unique(mutation, r"^pub\(crate\) fn crap\(.*?^\}"),
    "DECISION": unique(
        pipeline, r"^        (let crap = [^\n]+;\n        let mut failed = [^\n]+;)"
    ),
}
template = Path("verification/pdd/gate.rs.in").read_text()
print(re.sub(r"@([A-Z_]+)@", lambda m: parts[m[1]], template))
