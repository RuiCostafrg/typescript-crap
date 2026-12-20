# Worker admission and CRAP scoring

On Linux with pdd-kit 0.0.14, Python 3 and GCC, run from the repository root

```sh
pdd-kit tool verus install
bash verification/pdd/prove.sh
```

The `pdd` job uses pdd-kit's pinned Verus 0.2026.11.29.f823b28, Z3 and
Rust 1.100.0. It expects four verified functions, compiles the harness and
runs the replay. None of these tools or proof files enter the scanner crate.

## What Verus checks

* **Worker admission.** For every input to `must_wait`, a file may proceed
  exactly when there is a free window slot and the byte policy allows it.
  With zero bytes outstanding, even an oversized file may start. Otherwise
  the mathematical sum must fit the byte budget. A budget of `usize::MAX`
  accepts even a sum beyond that value because the implementation saturates.
  The scanner uses 64 MiB. This checks the production predicate in isolation.
  It does not verify queue accounting, scheduling or progress.
* **Exact score.** For positive complexity `c` and `h` covered lines out of
  `n > 0`, multiply the [documented score](../../docs/CLI.md) by `n³` to get
  `c²(n − h)³ + cn³`. For arbitrary integer counts, the score lies between
  `c` and `c² + c`. Only full coverage reaches the lower bound and only zero
  coverage reaches the upper bound. Increasing coverage at fixed `c` and
  `n` strictly lowers the score. The executable reference computes that
  numerator without overflow for every `u32` complexity and valid `u16`
  count pair with nonzero total.

## What the replay checks

The replay compares Rust's `f64` score with the verified reference for 2,367
cases. Powers of two as denominators and a numerator below 2⁵³ keep these
cases exact. For each score the threshold one representable value below it
must fail, a tie and the next higher threshold must pass. The separate
3/5 case at complexity 5 checks the rounding boundary from
[the CLI regression](../../tests/cli.rs). The exact result is 6.6 and the
Rust result lies one representable step above the literal `6.6`.

These are tests of the floating-point arithmetic and initial threshold
decision. Coverage collection, empty line sets, baseline and mutation
overrides, and formatted output are outside this harness.

## Trust boundary

[assemble.py](assemble.py) reads the current [pipeline](../../src/pipeline.rs)
and [score function](../../src/mutation.rs) on every run. It requires unique
source matches, inserts the original predicate body under its contract and
includes the original score function and adjacent scoring and comparison
statements in an ordinary Rust replay with minimal input structs. Review
the extraction when changing those items. Inspect the generated Rust with
`python3 verification/pdd/assemble.py`. The checks rely on this extraction,
the compiler, Verus, its standard-library specifications (including
saturating addition) and Z3. There are no project axioms or admitted proofs.

To challenge the gate in a scratch checkout, change `handed_out >= limits.window`
to `>` and rerun. Verus must reject the postcondition. Restore the predicate
and change `crap > context.threshold` to `>=`. Verification should pass and
the replay must fail on equality.
