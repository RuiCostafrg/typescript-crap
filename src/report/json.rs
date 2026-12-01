use crate::{FunctionScore, MutationEvidence, Report};
use serde::{Serialize, Serializer, ser::SerializeStruct};

/// Keep the report summaries and stream only gate-failing rows in both arrays.
pub(super) struct FailingReport<'a>(pub &'a Report);

impl Serialize for FailingReport<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let report = self.0;
        let mut state = serializer.serialize_struct(
            "Report",
            8 + usize::from(!report.syntax_errors.is_empty())
                + usize::from(report.mutation.is_some()),
        )?;
        state.serialize_field("version", &report.version)?;
        state.serialize_field("threshold", &report.threshold)?;
        state.serialize_field("files_scanned", &report.files_scanned)?;
        state.serialize_field("failed", &report.failed)?;
        state.serialize_field("files_missing_coverage", &report.files_missing_coverage)?;
        state.serialize_field(
            "functions_missing_coverage",
            &report.functions_missing_coverage,
        )?;
        state.serialize_field("completeness_failed", &report.completeness_failed)?;
        state.serialize_field(
            "functions",
            &FailingRows {
                scores: &report.functions,
                rows: &report.functions,
            },
        )?;
        if !report.syntax_errors.is_empty() {
            state.serialize_field("syntax_errors", &report.syntax_errors)?;
        }
        if let Some(evidence) = &report.mutation {
            state.serialize_field(
                "mutation",
                &FailingMutation {
                    evidence,
                    scores: &report.functions,
                },
            )?;
        }
        state.end()
    }
}

struct FailingMutation<'a> {
    evidence: &'a MutationEvidence,
    scores: &'a [FunctionScore],
}

impl Serialize for FailingMutation<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let m = self.evidence;
        let mut state = serializer.serialize_struct("MutationEvidence", 16)?;
        state.serialize_field("tool", m.tool)?;
        state.serialize_field("source_binding", m.source_binding)?;
        state.serialize_field("report_schema_version", &m.report_schema_version)?;
        state.serialize_field("run_complete", &m.run_complete)?;
        state.serialize_field("mutators", &m.mutators)?;
        state.serialize_field("mutator_families", &m.mutator_families)?;
        state.serialize_field("mutants_in_functions", &m.mutants_in_functions)?;
        state.serialize_field("mutants_outside_functions", &m.mutants_outside_functions)?;
        state.serialize_field("mutants_outside_selection", &m.mutants_outside_selection)?;
        state.serialize_field("files_with_mutants", &m.files_with_mutants)?;
        state.serialize_field("files_without_mutants", &m.files_without_mutants)?;
        state.serialize_field("files_not_in_report", &m.files_not_in_report)?;
        state.serialize_field(
            "functions_failed_by_mutation_only",
            &m.functions_failed_by_mutation_only,
        )?;
        state.serialize_field("equivalent_acknowledged", &m.equivalent_acknowledged)?;
        state.serialize_field("unmatched_equivalents", &m.unmatched_equivalents)?;
        state.serialize_field(
            "functions",
            &FailingRows {
                scores: self.scores,
                rows: &m.functions,
            },
        )?;
        state.end()
    }
}

struct FailingRows<'a, T> {
    scores: &'a [FunctionScore],
    rows: &'a [T],
}

impl<T: Serialize> Serialize for FailingRows<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            self.scores
                .iter()
                .zip(self.rows)
                .filter_map(|(score, row)| score.failed.then_some(row)),
        )
    }
}
