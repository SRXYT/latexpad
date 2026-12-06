//! Reading a compiler's log into problems a person can act on.
//!
//! Both engines leave behind hostile text: TeX's own transcript, Tectonic's
//! wrapper notices around it, and latexmk's chatter. Everything here exists to
//! answer one question — how many *document* errors did the last compile
//! produce, and where — so the status bar can say `1 error` and a problems
//! panel can list the lines.
//!
//! This is a port of `tauri/src/compilelog.ts`, which the webview build used.
//! The parsing lives in Rust rather than in the view because it is the only
//! place that knows the engines' shapes: a `GPUI` view should receive problems,
//! not split log lines, and this way the rules are unit-tested once instead of
//! re-derived at each call site.
//!
//! Four shapes are understood, and nothing else is:
//!
//! * `error: main.tex:12: Undefined control sequence` — Tectonic's summary
//!   line, printed to stdout before it dumps the transcript.
//! * `! Undefined control sequence.` followed a line or two later by
//!   `l.12 Hello \foo` — the classic TeX banner, emitted by every engine.
//! * `LaTeX Warning: Reference ... on input line 12.` — warnings exist only in
//!   the `.log` transcript, so they are read from there, and the line number
//!   comes from the `on input line` tail.
//! * Tectonic's wrapper notices (`error: something bad happened inside XeTeX`,
//!   `error: the XeTeX engine had an unrecoverable error`). These are *not*
//!   document errors and must never become problems.

use std::collections::HashSet;

/// How bad a problem is. The panel colours errors red and warnings amber.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// The compile stopped, or would have without non-stop mode.
    Error,
    /// TeX carried on but said something worth reading.
    Warning,
}

/// One thing the engine complained about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The file the engine named, when it named one.
    pub file: Option<String>,
    /// 1-based line, when the log gives one.
    pub line: Option<u32>,
    pub severity: Severity,
    pub message: String,
}

/// Everything the last compile had to say, in one value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Errors first, then warnings, each group in log order.
    pub problems: Vec<Problem>,
    pub errors: usize,
    pub warnings: usize,
}

/// Upper bound: a runaway document should not build an unbounded list.
const MAX_PROBLEMS: usize = 50;

/// `LaTeX Warning: …`, `Package babel Warning: …`.
const WARNING_PREFIXES: [&str; 4] = ["LaTeX", "Package", "Class", "pdfTeX"];

/// `… on input line 12.` / `… on line 12.` — where a warning points.
const WARNING_LINE_MARKERS: [&str; 2] = ["on input line ", "on line "];

/// Read a Tectonic/latexmk log into problems, errors first.
///
/// The same mistake usually reaches us twice — once as an engine summary line,
/// once inside the dumped transcript — so problems are de-duplicated by message
/// and line. Warnings follow the errors, each group in log order.
pub fn parse(log: &str) -> Summary {
    let lines: Vec<&str> = log.split('\n').collect();
    let mut errors: Vec<Problem> = Vec::new();
    let mut warnings: Vec<Problem> = Vec::new();
    let mut seen_errors: HashSet<String> = HashSet::new();
    let mut seen_warnings: HashSet<String> = HashSet::new();

    for (index, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }

        if let Some((file, number, message)) = summary_problem(line) {
            push_unique(
                &mut errors,
                &mut seen_errors,
                Problem {
                    file: Some(file),
                    line: Some(number),
                    severity: Severity::Error,
                    message,
                },
            );
            continue;
        }

        if let Some(message) = banner_message(line) {
            // `!  ==> Fatal error occurred, no output PDF file produced!` only
            // restates a failure the banner above it already recorded.
            if message.starts_with("==>") {
                continue;
            }
            // The source echo follows the banner within a couple of lines.
            let window = &lines[index + 1..lines.len().min(index + 6)];
            let number = window.iter().find_map(|next| context_line(next.trim()));
            push_unique(
                &mut errors,
                &mut seen_errors,
                Problem {
                    file: None,
                    line: number,
                    severity: Severity::Error,
                    message: message.to_string(),
                },
            );
            continue;
        }

        if let Some(message) = warning_message(line) {
            push_unique(
                &mut warnings,
                &mut seen_warnings,
                Problem {
                    file: None,
                    line: line_named_in(message),
                    severity: Severity::Warning,
                    message: message.to_string(),
                },
            );
        }
    }

    let problems = errors.iter().chain(warnings.iter()).cloned().collect();
    Summary {
        problems,
        errors: errors.len(),
        warnings: warnings.len(),
    }
}

/// The one-line readout the status bar shows.
///
/// Errors win the headline; warnings are appended so both facts stay visible:
/// `1 error`, `3 errors`, `No errors`, `No errors · 2 warnings`,
/// `1 error · 2 warnings`.
pub fn describe(summary: &Summary) -> String {
    let errors = match summary.errors {
        0 => "No errors".to_string(),
        1 => "1 error".to_string(),
        count => format!("{count} errors"),
    };
    match summary.warnings {
        0 => errors,
        warnings => {
            let plural = if warnings == 1 { "" } else { "s" };
            format!("{errors} · {warnings} warning{plural}")
        }
    }
}

/// `error: main.tex:12: Undefined control sequence` (Tectonic's summary).
///
/// Returns `(file, line, message)`. The file token stops at the first `:` or
/// whitespace and must end in `.tex`, which is itself what rejects Tectonic's
/// wrapper lines: in `error: something bad happened inside XeTeX; its output
/// follows:` the token before the colon is the word `error`, not a path.
fn summary_problem(line: &str) -> Option<(String, u32, String)> {
    let rest = match line.strip_prefix("error:") {
        Some(after) => after.trim_start(),
        None => line,
    };
    let colon = rest.find(':')?;
    let file = &rest[..colon];
    if !file.ends_with(".tex") || file.chars().any(char::is_whitespace) {
        return None;
    }
    let after = &rest[colon + 1..];
    let digits_end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    if digits_end == 0 {
        return None;
    }
    let number: u32 = after[..digits_end].parse().ok()?;
    // The line number must be followed by the second colon of `file:12: msg`.
    let message = after[digits_end..].strip_prefix(':')?.trim();
    if message.is_empty() {
        return None;
    }
    Some((file.to_string(), number, message.to_string()))
}

/// `! Undefined control sequence.` (classic TeX banner, both engines).
fn banner_message(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('!')?;
    if !rest.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let message = rest.trim();
    (!message.is_empty()).then_some(message)
}

/// `l.3 Hello \undefinedcommand` — the source line for the banner above it.
fn context_line(line: &str) -> Option<u32> {
    let after = line.strip_prefix("l.")?;
    let digits_end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    if digits_end == 0 {
        return None;
    }
    // A word character right after the digits (`l.3x`) is not a line echo.
    if after[digits_end..].chars().next().is_some_and(is_word_char) {
        return None;
    }
    after[..digits_end].parse().ok()
}

/// `LaTeX Warning: …` and friends, with the `Warning:` body trimmed.
fn warning_message(line: &str) -> Option<&str> {
    let rest = WARNING_PREFIXES.iter().find_map(|prefix| {
        let rest = line.strip_prefix(prefix)?;
        // `\b` in the old regex: the prefix has to end at a word boundary, so
        // `LaTeXFont Warning:` is not a LaTeX warning.
        rest.chars()
            .next()
            .is_none_or(|c| !is_word_char(c))
            .then_some(rest)
    })?;
    let at = rest.find("Warning:")?;
    // `[^:]*Warning:` — a colon before the keyword means a different shape.
    if rest[..at].contains(':') {
        return None;
    }
    let message = rest[at + "Warning:".len()..].trim();
    (!message.is_empty()).then_some(message)
}

/// The line a warning names in its tail: `… undefined on input line 12.`
fn line_named_in(message: &str) -> Option<u32> {
    let mut found: Option<(usize, u32)> = None;
    for marker in WARNING_LINE_MARKERS {
        let Some(at) = message.find(marker) else {
            continue;
        };
        let digits = &message[at + marker.len()..];
        let digits_end = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        let Ok(number) = digits[..digits_end].parse::<u32>() else {
            continue;
        };
        // The regex scans left to right, so the earliest marker wins.
        if found.is_none_or(|(earliest, _)| at < earliest) {
            found = Some((at, number));
        }
    }
    found.map(|(_, number)| number)
}

/// Add a problem unless an equivalent one is already listed.
fn push_unique(problems: &mut Vec<Problem>, seen: &mut HashSet<String>, problem: Problem) {
    if problems.len() >= MAX_PROBLEMS {
        return;
    }
    if !seen.insert(dedup_key(&problem.message, problem.line)) {
        return;
    }
    problems.push(problem);
}

/// The identity of a problem across the log's two views of it: the summary
/// spells `Undefined control sequence`, the banner `Undefined control
/// sequence.` — only the trailing full stop and the case differ.
fn dedup_key(message: &str, line: Option<u32>) -> String {
    let trimmed = message.strip_suffix('.').unwrap_or(message);
    match line {
        Some(number) => format!("{}#{number}", trimmed.to_lowercase()),
        None => trimmed.to_lowercase(),
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    // Logs captured with `tectonic -X compile --keep-logs` on this machine
    // (Tectonic 0.17.0). `compiler.rs` hands `parse` the engine's stdout with
    // the `.log` transcript appended, so the fixtures are exactly that, with
    // only the host's `Fontconfig warning:` chatter dropped.
    //
    // `bad.tex` is a document class plus `Hello \undefinedcommand`;
    // `warn.tex` has an overfull `\hbox` and a `\ref{nowhere}`; `clean.tex` is
    // plain text.

    /// One undefined control sequence, seen three times: Tectonic's summary
    /// line, the transcript inside its stdout, and the `.log` it wrote.
    const BAD_LOG: &str = r#"note: "version 2" Tectonic command-line interface activated
note: Running TeX ...
note: Writing `bad.log` (2.0751953125 KiB)
error: bad.tex:3: Undefined control sequence
error: something bad happened inside XeTeX; its output follows:

===============================================================================
(bad.tex
LaTeX2e <2021-11-15> patch level 1
L3 programming layer <2022-02-24> (article.cls
Document Class: article 2021/10/04 v1.4n Standard LaTeX document class
(size10.clo)) (l3backend-xetex.def)
No file bad.aux.
(ts1cmr.fd)
! Undefined control sequence.
l.3 Hello \undefinedcommand
                           
No pages of output.
Transcript written on bad.log.
===============================================================================
error: the XeTeX engine had an unrecoverable error
caused by: halted on potentially-recoverable error as specified
**
(bad.tex
LaTeX2e <2021-11-15> patch level 1
L3 programming layer <2022-02-24> (article.cls
Document Class: article 2021/10/04 v1.4n Standard LaTeX document class
(size10.clo
File: size10.clo 2021/10/04 v1.4n Standard LaTeX file (size option)
)
\c@part=\count181
\c@section=\count182
\c@subsection=\count183
\c@subsubsection=\count184
\c@paragraph=\count185
\c@subparagraph=\count186
\c@figure=\count187
\c@table=\count188
\abovecaptionskip=\skip47
\belowcaptionskip=\skip48
\bibindent=\dimen138
) (l3backend-xetex.def
File: l3backend-xetex.def 2022-02-07 L3 backend support: XeTeX
\c__kernel_sys_dvipdfmx_version_int=\count189
\l__color_backend_stack_int=\count190
\g__color_backend_stack_int=\count191
\g__graphics_track_int=\count192
\l__pdf_internal_box=\box50
\g__pdf_backend_object_int=\count193
\g__pdf_backend_annotation_int=\count194
\g__pdf_backend_link_int=\count195
)
No file bad.aux.
\openout1 = `bad.aux'.

LaTeX Font Info:    Checking defaults for OML/cmm/m/it on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OMS/cmsy/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OT1/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for T1/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for TS1/cmr/m/n on input line 2.
LaTeX Font Info:    Trying to load font information for TS1+cmr on input line 2
.
(ts1cmr.fd
File: ts1cmr.fd 2019/12/16 v2.5j Standard LaTeX font definitions
)
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for TU/lmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OMX/cmex/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for U/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.

! Undefined control sequence.
l.3 Hello \undefinedcommand
                           
No pages of output.
"#;

    const CLEAN_LOG: &str = r#"**
(clean.tex
LaTeX2e <2021-11-15> patch level 1
L3 programming layer <2022-02-24> (article.cls
Document Class: article 2021/10/04 v1.4n Standard LaTeX document class
(size10.clo
File: size10.clo 2021/10/04 v1.4n Standard LaTeX file (size option)
)
\c@part=\count181
\c@section=\count182
\c@subsection=\count183
\c@subsubsection=\count184
\c@paragraph=\count185
\c@subparagraph=\count186
\c@figure=\count187
\c@table=\count188
\abovecaptionskip=\skip47
\belowcaptionskip=\skip48
\bibindent=\dimen138
) (l3backend-xetex.def
File: l3backend-xetex.def 2022-02-07 L3 backend support: XeTeX
\c__kernel_sys_dvipdfmx_version_int=\count189
\l__color_backend_stack_int=\count190
\g__color_backend_stack_int=\count191
\g__graphics_track_int=\count192
\l__pdf_internal_box=\box50
\g__pdf_backend_object_int=\count193
\g__pdf_backend_annotation_int=\count194
\g__pdf_backend_link_int=\count195
) (clean.aux)
\openout1 = `clean.aux'.

LaTeX Font Info:    Checking defaults for OML/cmm/m/it on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OMS/cmsy/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OT1/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for T1/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for TS1/cmr/m/n on input line 2.
LaTeX Font Info:    Trying to load font information for TS1+cmr on input line 2
.
 (ts1cmr.fd
File: ts1cmr.fd 2019/12/16 v2.5j Standard LaTeX font definitions
)
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for TU/lmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OMX/cmex/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for U/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
 [1

] (clean.aux) )
Output written on clean.xdv (1 page, 432 bytes).
"#;

    /// Warnings only. Tectonic's stdout warnings (`warning: warn.tex:3: Overfull
    /// \hbox ...`) are engine notices, not document problems: the `.log`
    /// transcript is the authority, and the reference warnings in it name their
    /// line with `on input line`.
    const WARN_LOG: &str = r#"note: "version 2" Tectonic command-line interface activated
note: Running TeX ...
note: Rerunning TeX because "warn.aux" changed ...
note: Running xdvipdfmx ...
note: Writing `warn.log` (2.2451171875 KiB)
note: Writing `warn.pdf` (5.2509765625 KiB)
note: Skipped writing 1 intermediate files (use --keep-intermediates to keep them)
warning: warn.tex:3: Overfull \hbox (73.86pt too wide) detected at line 3
warning: warn.tex:3: Overfull \hbox (73.86pt too wide) detected at line 3
warning: warnings were issued by the TeX engine; use --print and/or --keep-logs for details.
**
(warn.tex
LaTeX2e <2021-11-15> patch level 1
L3 programming layer <2022-02-24> (article.cls
Document Class: article 2021/10/04 v1.4n Standard LaTeX document class
(size10.clo
File: size10.clo 2021/10/04 v1.4n Standard LaTeX file (size option)
)
\c@part=\count181
\c@section=\count182
\c@subsection=\count183
\c@subsubsection=\count184
\c@paragraph=\count185
\c@subparagraph=\count186
\c@figure=\count187
\c@table=\count188
\abovecaptionskip=\skip47
\belowcaptionskip=\skip48
\bibindent=\dimen138
) (l3backend-xetex.def
File: l3backend-xetex.def 2022-02-07 L3 backend support: XeTeX
\c__kernel_sys_dvipdfmx_version_int=\count189
\l__color_backend_stack_int=\count190
\g__color_backend_stack_int=\count191
\g__graphics_track_int=\count192
\l__pdf_internal_box=\box50
\g__pdf_backend_object_int=\count193
\g__pdf_backend_annotation_int=\count194
\g__pdf_backend_link_int=\count195
) (warn.aux)
\openout1 = `warn.aux'.

LaTeX Font Info:    Checking defaults for OML/cmm/m/it on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OMS/cmsy/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OT1/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for T1/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for TS1/cmr/m/n on input line 2.
LaTeX Font Info:    Trying to load font information for TS1+cmr on input line 2
.
 (ts1cmr.fd
File: ts1cmr.fd 2019/12/16 v2.5j Standard LaTeX font definitions
)
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for TU/lmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for OMX/cmex/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.
LaTeX Font Info:    Checking defaults for U/cmr/m/n on input line 2.
LaTeX Font Info:    ... okay on input line 2.

Overfull \hbox (73.86pt too wide) detected at line 3
\TU/lmr/m/n/10 Overfull box here
 []


LaTeX Warning: Reference `nowhere' on page 1 undefined on input line 4.

[1

] (warn.aux)

LaTeX Warning: There were undefined references.

 )
Output written on warn.xdv (1 page, 752 bytes).
"#;

    #[test]
    fn undefined_control_sequence_is_a_single_error() {
        // Summary line, dumped transcript, and .log: three views of one error.
        assert_eq!(BAD_LOG.matches("Undefined control sequence").count(), 3);

        let summary = parse(BAD_LOG);
        assert_eq!(
            summary.problems.len(),
            1,
            "problems: {:?}",
            summary.problems
        );
        assert_eq!(summary.errors, 1);
        assert_eq!(summary.warnings, 0);

        let problem = &summary.problems[0];
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(problem.file.as_deref(), Some("bad.tex"));
        // `l.3 Hello \\undefinedcommand` — the line TeX names.
        assert_eq!(problem.line, Some(3));
        assert_eq!(problem.message, "Undefined control sequence");
        assert_eq!(describe(&summary), "1 error");
    }

    #[test]
    fn clean_log_has_no_problems() {
        let summary = parse(CLEAN_LOG);
        assert_eq!(summary.errors, 0, "problems: {:?}", summary.problems);
        assert_eq!(summary.warnings, 0);
        assert!(summary.problems.is_empty());
        assert_eq!(describe(&summary), "No errors");
    }

    #[test]
    fn warnings_are_read_from_the_transcript() {
        let summary = parse(WARN_LOG);
        assert_eq!(summary.errors, 0, "problems: {:?}", summary.problems);
        assert_eq!(summary.warnings, 2);

        // The undefined reference names its line; the follow-up notice does not.
        let first = &summary.problems[0];
        assert_eq!(first.severity, Severity::Warning);
        assert_eq!(first.line, Some(4));
        assert!(
            first.message.contains("nowhere"),
            "message: {}",
            first.message
        );
        assert!(first.message.contains("on input line 4"));
        assert_eq!(summary.problems[1].line, None);
        assert!(summary.problems[1].message.contains("undefined references"));

        assert_eq!(describe(&summary), "No errors · 2 warnings");
    }

    #[test]
    fn summary_line_and_banner_are_one_problem() {
        // The shape Tectonic prints: summary first, then a transcript that
        // repeats the banner with the source echo.
        let log = "error: main.tex:12: Undefined control sequence\n\
                   error: something bad happened inside XeTeX; its output follows:\n\
                   ! Undefined control sequence.\n\
                   l.12 Hello \\oops\n";
        let summary = parse(log);
        assert_eq!(summary.errors, 1);
        assert_eq!(summary.problems.len(), 1);
        let problem = &summary.problems[0];
        assert_eq!(problem.file.as_deref(), Some("main.tex"));
        assert_eq!(problem.line, Some(12));
        assert_eq!(problem.message, "Undefined control sequence");
    }

    #[test]
    fn tec_wrapper_lines_are_not_problems() {
        // Verbatim from Tectonic's stderr around a failed XeTeX run.
        let log = "note: \"version 2\" Tectonic command-line interface activated\n\
                   note: Running TeX ...\n\
                   error: something bad happened inside XeTeX; its output follows:\n\
                   error: the XeTeX engine had an unrecoverable error\n\
                   caused by: halted on potentially-recoverable error as specified\n";
        let summary = parse(log);
        assert_eq!(summary.errors, 0, "problems: {:?}", summary.problems);
        assert_eq!(summary.warnings, 0);
        assert!(summary.problems.is_empty());
        assert_eq!(describe(&summary), "No errors");
    }

    #[test]
    fn fatal_notice_does_not_add_a_second_error() {
        // latexmk's closing notice restates the banner above it.
        let log = "! Undefined control sequence.\nl.3 Hello \\undefinedcommand\n\
                   !  ==> Fatal error occurred, no output PDF file produced!\n";
        let summary = parse(log);
        assert_eq!(summary.errors, 1, "problems: {:?}", summary.problems);
        assert_eq!(summary.problems[0].line, Some(3));
    }

    #[test]
    fn a_runaway_log_is_capped() {
        let mut log = String::new();
        for number in 1..=80 {
            log.push_str(&format!("error: big.tex:{number}: Bad thing {number}\n"));
        }
        assert_eq!(parse(&log).errors, MAX_PROBLEMS);
    }

    #[test]
    fn describe_matches_the_status_bar_wording() {
        let summary = |errors, warnings| Summary {
            problems: Vec::new(),
            errors,
            warnings,
        };
        assert_eq!(describe(&summary(0, 0)), "No errors");
        assert_eq!(describe(&summary(1, 0)), "1 error");
        assert_eq!(describe(&summary(3, 0)), "3 errors");
        assert_eq!(describe(&summary(0, 1)), "No errors · 1 warning");
        assert_eq!(describe(&summary(0, 2)), "No errors · 2 warnings");
        assert_eq!(describe(&summary(1, 2)), "1 error · 2 warnings");
    }
}
