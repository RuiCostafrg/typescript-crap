# Production-linked check

`python3 verification/lean/check_extracted.py` checks the current production Rust score and strict threshold patterns before emitting Lean. The bounded Lean translated model checks 51,300 adjacent percentage transitions, 513 full-coverage points and two negative controls. Translation assumes standard Float multiplication for `powi(2/3)` and is not a proof of Rust lowering or compiler behavior. Unproved modules: JS/TS AST complexity, source coverage and completeness, mutation attribution, baseline, CLI/config selection, reports and workflow integrations.
