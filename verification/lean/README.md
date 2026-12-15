# Strict CRAP gate audit

Main audited at `65f286f27785d4d26fc1c67981885e3f7645498c`. The important distinction: at complexity 5, coverage 60%, and threshold 6.6, the floating-point score can be slightly greater than the threshold even if the display rounds it to 6.6. Turning a displayed score into a gate decision is not equivalent to comparing the raw score. The fix for that downstream guidance is in RuiCostafrg/crap-agent-tools#8; no scanner policy change is proposed here.

`src/pipeline.rs` compares the raw score using `>`, then separately ORs in mutation failures. `src/baseline.rs` can suppress a score failure, but preserves mutation and completeness failures. The model describes the raw score only, not the mutation gate, coverage import or baseline matcher.

Reproduce: `lean verification/lean/ScannerGate.lean` with Lean 4.35.0. Checked five concrete Float properties (including the rounded-vs-raw negative control) and three general exact-integer score properties. The integer monotonicity result does not establish exact arithmetic in the scanner, nor does the Float model verify the compiler, the scanner binary, scanner adapters or other subsystems. Source review here focused on report rounding and mutation OR composition; no Cargo suite was run for this PR.
