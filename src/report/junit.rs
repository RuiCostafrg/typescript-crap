//! JUnit XML for CI test-report views: one test case per selected function,
//! one per unparsable file, and one for the completeness gate. A test case
//! fails exactly when the matching SARIF result would be reported.
use super::xml_attribute;
use crate::{FunctionMutation, FunctionScore, Report};
use std::io::Write;

pub(super) fn write(report: &Report, mut s: impl Write) -> anyhow::Result<()> {
    let mutation = report.mutation.as_ref().map(|m| &m.functions);
    let failed_functions = report.functions.iter().filter(|f| f.failed).count();
    let tests = report.functions.len() + report.syntax_errors.len() + 1;
    let failures =
        failed_functions + report.syntax_errors.len() + usize::from(report.completeness_failed);
    let counts = format!("tests=\"{tests}\" failures=\"{failures}\" errors=\"0\"");
    write!(
        s,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"ts-crap\" {counts}>\n  <testsuite name=\"ts-crap\" {counts} skipped=\"0\">\n    <properties>\n      <property name=\"threshold\" value=\"{}\"/>\n      <property name=\"files-scanned\" value=\"{}\"/>\n      <property name=\"gate\" value=\"{}\"/>\n    </properties>\n",
        report.threshold,
        report.files_scanned,
        if report.failed { "fail" } else { "pass" }
    )?;
    for (index, f) in report.functions.iter().enumerate() {
        let evidence = mutation.map(|m| &m[index]).filter(|m| m.failed);
        function_case(f, report.threshold, evidence, &mut s)?;
    }
    for e in &report.syntax_errors {
        let path = xml_attribute(&e.path);
        writeln!(
            s,
            "    <testcase classname=\"{path}\" name=\"parse\" file=\"{path}\" line=\"{}\">\n      <failure type=\"TSCRAP002\" message=\"{}\"/>\n    </testcase>",
            e.line,
            xml_attribute(&format!("Not scored: {}", e.message))
        )?;
    }
    s.write_all(b"    <testcase classname=\"ts-crap\" name=\"coverage completeness\"")?;
    if report.completeness_failed {
        writeln!(
            s,
            ">\n      <failure type=\"TSCRAP002\" message=\"{}\"/>\n    </testcase>",
            xml_attribute(&format!(
                "Incomplete selection: {} files and {} functions missing coverage; {} files not scored",
                report.files_missing_coverage,
                report.functions_missing_coverage,
                report.syntax_errors.len()
            ))
        )?;
    } else {
        s.write_all(b"/>\n")?;
    }
    s.write_all(b"  </testsuite>\n</testsuites>\n")?;
    Ok(())
}

fn function_case(
    f: &FunctionScore,
    threshold: f64,
    mutation: Option<&FunctionMutation>,
    mut s: impl Write,
) -> anyhow::Result<()> {
    let path = xml_attribute(&f.path);
    write!(
        s,
        "    <testcase classname=\"{path}\" name=\"{} ({}:{})\" file=\"{path}\" line=\"{}\"",
        xml_attribute(&f.name),
        f.line,
        f.column,
        f.line
    )?;
    if !f.failed {
        s.write_all(b"/>\n")?;
        return Ok(());
    }
    let (kind, message) = match mutation {
        Some(m) => (
            "TSCRAP003",
            format!(
                "{} surviving and {} uncovered mutants; mutation gate failed (CRAP {:.3}, threshold {threshold})",
                m.survived, m.no_coverage, f.crap
            ),
        ),
        None => (
            "TSCRAP001",
            format!("CRAP {:.3} exceeds threshold {threshold}", f.crap),
        ),
    };
    writeln!(
        s,
        ">\n      <failure type=\"{kind}\" message=\"{}\">complexity {}, coverage {:.1}%, CRAP {:.3}</failure>\n    </testcase>",
        xml_attribute(&message),
        f.complexity,
        f.coverage * 100.0,
        f.crap
    )?;
    Ok(())
}
