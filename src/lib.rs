//! TypeScript CRAP analysis. Filesystem/Git selection, source-bound coverage, and reports.
//! See the README for the scoring convention and coverage approximation.
mod analysis;
pub mod baseline;
mod config;
mod coverage;
mod identity;
pub use identity::{FunctionIdentity, InvalidFunctionIdentity};
mod mutation;
pub use mutation::{
    EvidenceKind, FunctionMutation, MutationEvidence, MutatorScope, UnmatchedEquivalent,
};
mod pipeline;
mod report;
pub use report::terminal as escape_terminal;
mod selection;
mod validation;

use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use serde::Serialize;
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Format {
    Text,
    Json,
    Xml,
    Html,
    Sarif,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Sort {
    #[default]
    Path,
    Crap,
}

/// What a scan does with a selected source that does not parse as TypeScript.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
#[non_exhaustive]
pub enum OnSyntaxError {
    /// Abort the whole scan with an error (exit 2). The default.
    #[default]
    Fail,
    /// Score every other file, list unparsable files in the report, and fail the
    /// completeness gate.
    Report,
}

/// Opt-in scan settings added after 2.0. Construct with `ScanExtensions::default()`
/// and set fields, so later additions stay compatible.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct ScanExtensions {
    pub on_syntax_error: OnSyntaxError,
    /// Oximut JSON report (schema version 1) for these sources, relative to the
    /// caller's current directory. None, the default, leaves every result unchanged.
    pub mutation_report: Option<PathBuf>,
    /// Worker threads that analyze selected files; 0 and 1 (the default) analyze
    /// on the calling thread. Selections of fewer than 32 files always do. Files
    /// are still read and verified on the calling thread in order, and the report
    /// and any error are the same for every value.
    pub jobs: usize,
}

/// A selected source that could not be parsed, at its first syntax error.
#[derive(Debug, Serialize)]
pub struct UnparsedFile {
    pub path: String,
    pub line: usize,
    /// One-based UTF-8 byte column, like `FunctionScore::column`.
    pub column: usize,
    /// One-based UTF-16 column for SARIF consumers.
    pub column_utf16: usize,
    pub message: String,
}

/// Presentation only: the full report always determines the gate and baseline.
#[derive(Debug, Default)]
pub struct RenderOptions {
    pub only_failing: bool,
    pub sort: Sort,
    pub top: Option<usize>,
}

impl RenderOptions {
    pub fn validate(&self, format: Format) -> Result<()> {
        if self.top == Some(0) {
            bail!("--top must be greater than zero");
        }
        if (self.sort != Sort::Path || self.top.is_some())
            && !matches!(format, Format::Text | Format::Html)
        {
            bail!("report navigation options require text or html format");
        }
        if self.only_failing && matches!(format, Format::Sarif) {
            bail!("--only-failing is not supported in SARIF format");
        }
        Ok(())
    }
}

/// Source selection and quality-gate settings. Input paths are root-relative;
/// coverage paths are relative to the caller's current directory.
#[derive(Debug)]
pub struct ScanOptions {
    pub root: PathBuf,
    pub paths: Vec<PathBuf>,
    /// Explicit override; None inherits project configuration, then 10.
    pub threshold: Option<f64>,
    pub coverage: Option<PathBuf>,
    pub diff: Option<String>,
    pub pr: Option<String>,
    pub config: Option<PathBuf>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    /// Explicit override; None inherits project configuration, then false.
    pub require_coverage: Option<bool>,
    /// Explicit override; None inherits project configuration, then false.
    pub fail_on_empty: Option<bool>,
}
impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            root: PathBuf::from("."),
            paths: Vec::new(),
            threshold: None,
            coverage: None,
            diff: None,
            pr: None,
            config: None,
            include: Vec::new(),
            exclude: Vec::new(),
            require_coverage: None,
            fail_on_empty: None,
        }
    }
}

/// Reject non-finite or negative thresholds at both library and CLI seams.
pub fn validate_threshold(value: f64) -> Result<()> {
    if !value.is_finite() || value < 0.0 {
        bail!("threshold must be a finite nonnegative number");
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct FunctionScore {
    pub identity: FunctionIdentity,
    /// Shared by every function in one file.
    pub path: Arc<str>,
    pub name: String,
    pub line: usize,
    pub column: usize,
    /// One-based UTF-16 column for SARIF consumers (column remains byte based).
    pub column_utf16: usize,
    pub end_line: usize,
    pub complexity: u32,
    /// Fraction in [0, 1], not percentage
    pub coverage: f64,
    pub crap: f64,
    pub failed: bool,
}

#[derive(Debug, Serialize)]
pub struct Report {
    #[serde(skip)]
    source_paths: Vec<PathBuf>,
    /// Report path of the first file whose missing coverage fails the completeness gate.
    #[serde(skip)]
    first_missing_coverage: Option<String>,
    pub version: u32,
    pub threshold: f64,
    pub files_scanned: usize,
    pub failed: bool,
    pub files_missing_coverage: usize,
    pub functions_missing_coverage: usize,
    pub completeness_failed: bool,
    pub functions: Vec<FunctionScore>,
    /// Unparsable selected sources (only with `OnSyntaxError::Report`). Each one
    /// fails the completeness gate. Omitted from JSON when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub syntax_errors: Vec<UnparsedFile>,
    /// Mutation evidence (only with `ScanExtensions::mutation_report`). A function
    /// it lists as failed also has `FunctionScore::failed` set. Omitted from JSON
    /// when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mutation: Option<MutationEvidence>,
}

impl Report {
    /// Whether an absolute, canonical path was scanned (including type-only files).
    /// Report writers must not overwrite these inputs.
    pub fn is_source_path(&self, path: &std::path::Path) -> bool {
        self.source_paths
            .binary_search_by(|candidate| candidate.as_path().cmp(path))
            .is_ok()
    }

    /// For each function, whether mutation evidence alone puts it over the
    /// threshold. Baselines govern functions whose CRAP score already exceeds it.
    pub(crate) fn failed_by_mutation_only(&self) -> Vec<bool> {
        match &self.mutation {
            Some(mutation) => self
                .functions
                .iter()
                .zip(&mutation.functions)
                .map(|(f, m)| m.failed && f.crap <= self.threshold)
                .collect(),
            None => vec![false; self.functions.len()],
        }
    }
}

/// Analyze selected files. No report is published and no repository is modified.
/// Empty selections pass unless the effective fail_on_empty policy is enabled.
pub fn scan(args: &ScanOptions) -> Result<Report> {
    scan_with(args, &ScanExtensions::default())
}

/// `scan` with opt-in settings; `scan_with(args, &ScanExtensions::default())` is `scan(args)`.
pub fn scan_with(args: &ScanOptions, extensions: &ScanExtensions) -> Result<Report> {
    if let Some(threshold) = args.threshold {
        validate_threshold(threshold)?;
    }
    if args.diff.is_some() && args.pr.is_some() {
        bail!("--diff and --pr are mutually exclusive");
    }
    let root = args
        .root
        .canonicalize()
        .context("cannot resolve project root")?;
    if !root.is_dir() {
        bail!("project root is not a directory");
    }
    let rules = config::Rules::load(&root, args.config.as_ref(), &args.include, &args.exclude)?;
    let threshold = args.threshold.unwrap_or(rules.threshold);
    let require_coverage = args.require_coverage.unwrap_or(rules.require_coverage);
    let fail_on_empty = args.fail_on_empty.unwrap_or(rules.fail_on_empty);
    let selection = selection::files(
        &root,
        &args.paths,
        args.diff.as_deref(),
        args.pr.as_deref(),
        &rules.excluded_directories,
    )?;
    let mut files = selection.paths;
    let mut identities = std::collections::BTreeSet::new();
    let mut selected = Vec::new();
    for path in files {
        let relative = validation::source_path(path.strip_prefix(&root)?)?;
        if rules.matches(&relative) {
            if !identities.insert(relative) {
                bail!("duplicate source path identity");
            }
            selected.push(path);
        }
    }
    files = selected;
    let coverage = args
        .coverage
        .as_deref()
        .map(coverage::Coverage::load)
        .transpose()?;
    let mutation = extensions
        .mutation_report
        .as_deref()
        .map(|path| mutation::Mutation::load(path, &root))
        .transpose()?;
    // Validated by `Rules::load` even without a report; used only with one.
    let equivalents = mutation::Equivalents::new(if mutation.is_some() {
        rules.mutation_equivalent.clone()
    } else {
        Vec::new()
    });
    let mut totals = pipeline::Totals::default();
    let mut committed = if files.is_empty() || selection.committed.is_empty() {
        None
    } else {
        // Ids in load order, up to the first file without one: that file still
        // fails in `load`, after every file before it was verified.
        let ids = files
            .iter()
            .map_while(|path| selection.committed.get(path).cloned())
            .collect();
        Some(selection::BlobReader::new(&root, ids)?)
    };
    let mut load = |path: &PathBuf| -> Result<(String, String)> {
        let relative = validation::source_path(path.strip_prefix(&root)?)?;
        let source =
            std::fs::read_to_string(path).with_context(|| format!("cannot read {relative}"))?;
        if let Some(reader) = &mut committed {
            let oid = selection
                .committed
                .get(path)
                .context("selected source has no committed identity")?;
            reader.verify(oid, path, &source)?;
        }
        Ok((relative, source))
    };
    let context = pipeline::FileContext {
        coverage: coverage.as_ref(),
        threshold,
        on_syntax_error: extensions.on_syntax_error,
        mutation: mutation.as_ref(),
        equivalents: &equivalents,
    };
    pipeline::run(&files, extensions.jobs, &mut load, &context, &mut totals)?;
    if let Some(reader) = &mut committed {
        reader.finish()?;
    }
    let pipeline::Totals {
        mut functions,
        files_missing_coverage,
        functions_missing_coverage,
        first_missing_coverage,
        syntax_errors,
        mut mutated,
        mutants_in_selection,
        files_with_mutants,
        matched_equivalents,
        files_listed,
        ..
    } = totals;
    let first_missing_coverage = first_missing_coverage
        .filter(|_| require_coverage)
        .map(|index| validation::source_path(files[index].strip_prefix(&root)?))
        .transpose()?;
    if mutation.is_some() {
        // Sort both lists with one permutation so they stay parallel.
        let mut pairs: Vec<_> = functions.into_iter().zip(mutated).collect();
        pairs.sort_unstable_by(|(a, _), (b, _)| {
            (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column))
        });
        (functions, mutated) = pairs.into_iter().unzip();
    } else {
        functions
            .sort_unstable_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    }
    // An unparsable file is unscored evidence: the scan is incomplete under any policy.
    let completeness_failed = (fail_on_empty && functions.is_empty())
        || (require_coverage && (files_missing_coverage > 0 || functions_missing_coverage > 0))
        || !syntax_errors.is_empty();
    let only = functions
        .iter()
        .zip(&mutated)
        .filter(|(f, m)| m.failed && f.crap <= threshold)
        .count();
    let mutation = mutation.map(|mutation| {
        mutation.summary(
            mutated,
            mutants_in_selection,
            mutation::SelectedFiles {
                total: files.len(),
                with_mutants: files_with_mutants,
                listed: files_listed,
            },
            only,
            equivalents.unmatched(&matched_equivalents),
        )
    });
    let files_scanned = files.len();
    let report = Report {
        version: 1,
        source_paths: files,
        first_missing_coverage,
        threshold,
        files_scanned,
        files_missing_coverage,
        functions_missing_coverage,
        completeness_failed,
        failed: completeness_failed || functions.iter().any(|f| f.failed),
        functions,
        syntax_errors,
        mutation,
    };
    Ok(report)
}

/// Render a report without changing files or writing to stdout.
pub fn render(report: &Report, format: Format) -> Result<String> {
    render_with_options(report, format, &RenderOptions::default())
}

/// Filter/order human-readable rows without changing gate decisions or totals.
pub fn render_with_options(
    report: &Report,
    format: Format,
    options: &RenderOptions,
) -> Result<String> {
    let mut bytes = Vec::new();
    render_to_with_options(report, format, options, &mut bytes)?;
    Ok(String::from_utf8(bytes)?)
}

/// Stream a report. Writer failures may leave partial bytes in the supplied writer.
/// Analysis completes before rendering; use a staging file for atomic publication.
pub fn render_to<W: std::io::Write>(report: &Report, format: Format, writer: W) -> Result<()> {
    render_to_with_options(report, format, &RenderOptions::default(), writer)
}

/// Stream the complete report as JUnit XML for CI test-report views: one test
/// case per function, one per unparsable file, and one for the completeness
/// gate. A test case fails exactly when SARIF would report a result for it.
/// Writer failures may leave partial bytes in the supplied writer.
pub fn render_junit_to<W: std::io::Write>(report: &Report, writer: W) -> Result<()> {
    report::junit_to(report, writer)
}

/// Stream the complete report as GitLab Code Quality JSON: one issue per
/// failing function and one per unparsable file. A function's fingerprint is
/// keyed on its path and qualified name (token identity when anonymous) rather
/// than its line; an unparsable file's on its path. The completeness gate has no location, so
/// it is not an issue. Writer failures may leave partial bytes in the supplied writer.
pub fn render_code_quality_to<W: std::io::Write>(report: &Report, writer: W) -> Result<()> {
    report::code_quality_to(report, writer)
}

/// Stream with presentation options, preserving the full report's gate and totals.
pub fn render_to_with_options<W: std::io::Write>(
    report: &Report,
    format: Format,
    options: &RenderOptions,
    writer: W,
) -> Result<()> {
    options.validate(format)?;
    report::render_to(report, format, options, writer)
}
