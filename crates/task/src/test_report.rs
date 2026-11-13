//! Bounded, execution-independent test results. Report parsing never runs project code.

use anyhow::{Context as _, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};
use util::paths::PathWithPosition;

pub const MAX_TEST_REPORT_BYTES: usize = 16 * 1024 * 1024;
const MAX_CASES: usize = 20_000;
const MAX_MESSAGE_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestReportConfig {
    pub format: TestReportFormat,
    /// Report file, directory, or glob relative to the task working directory. Omit
    /// for Go JSON on stdout; that task runs with pipes instead of a PTY.
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TestReportFormat {
    GoJson,
    /// JUnit XML emitted by Maven, Gradle, pytest --junitxml, and JS reporters.
    Junit,
    /// Jest and Vitest --reporter=json output.
    JestJson,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestOutcome {
    Passed,
    Failed,
    Skipped,
    Cancelled,
    Incomplete,
}

impl TestOutcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Passed => "Passed",
            Self::Failed => "Failed",
            Self::Skipped => "Skipped",
            Self::Cancelled => "Cancelled",
            Self::Incomplete => "Incomplete",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestCase {
    pub suite: String,
    pub name: String,
    pub outcome: TestOutcome,
    pub duration_ms: Option<u64>,
    pub message: String,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestRunReport {
    pub label: String,
    pub cwd: Option<PathBuf>,
    pub exit_code: Option<i32>,
    pub outcome: TestOutcome,
    pub cases: Vec<TestCase>,
    pub error: Option<String>,
}

impl TestRunReport {
    pub fn finish(
        label: String,
        cwd: Option<PathBuf>,
        exit_code: Option<i32>,
        cancelled: bool,
        result: Result<Vec<TestCase>>,
    ) -> Self {
        let (mut cases, error) = match result {
            Ok(cases) => (cases, None),
            Err(error) => (Vec::new(), Some(format!("{error:#}"))),
        };
        if cancelled {
            for case in &mut cases {
                if case.outcome == TestOutcome::Incomplete {
                    case.outcome = TestOutcome::Cancelled;
                }
            }
        }
        let outcome = if cancelled {
            TestOutcome::Cancelled
        } else if exit_code.is_some_and(|code| code != 0)
            || cases.iter().any(|case| case.outcome == TestOutcome::Failed)
        {
            TestOutcome::Failed
        } else if error.is_some()
            || cases.is_empty()
            || exit_code.is_none()
            || cases
                .iter()
                .any(|case| case.outcome == TestOutcome::Incomplete)
        {
            TestOutcome::Incomplete
        } else {
            TestOutcome::Passed
        };
        Self {
            label,
            cwd,
            exit_code,
            outcome,
            cases,
            error,
        }
    }
}

fn append_message(target: &mut String, message: &str) {
    let mut remaining = MAX_MESSAGE_BYTES
        .saturating_sub(target.len())
        .min(message.len());
    while !message.is_char_boundary(remaining) {
        remaining -= 1;
    }
    target.push_str(&message[..remaining]);
}

pub fn parse_test_report(format: TestReportFormat, bytes: &[u8]) -> Result<Vec<TestCase>> {
    ensure!(
        bytes.len() <= MAX_TEST_REPORT_BYTES,
        "Test report exceeds the 16 MiB limit; use terminal output"
    );
    let text = std::str::from_utf8(bytes).context("Test report is not UTF-8")?;
    let mut cases = match format {
        TestReportFormat::GoJson => parse_go(text)?,
        TestReportFormat::Junit => parse_junit(text)?,
        TestReportFormat::JestJson => parse_jest(text)?,
    };
    ensure!(
        cases.len() <= MAX_CASES,
        "Test report exceeds the 20,000 case limit"
    );
    ensure!(
        !cases.is_empty(),
        "No test cases found; see terminal output"
    );
    for case in &mut cases {
        case.message = strip_report_colors(&case.message);
        infer_test_source(case);
    }
    Ok(cases)
}

fn strip_report_colors(message: &str) -> String {
    let mut remaining = message;
    let mut result = String::with_capacity(message.len());
    while !remaining.is_empty() {
        // pytest escapes XML-forbidden ESC bytes as #x1B even inside attributes.
        if let Some(parameters) = remaining
            .strip_prefix("\u{1b}[")
            .or_else(|| remaining.strip_prefix("#x1B["))
            .or_else(|| remaining.strip_prefix("#x1b["))
        {
            let length = parameters
                .bytes()
                .take_while(|byte| byte.is_ascii_digit() || matches!(byte, b';' | b':'))
                .count();
            if let Some(rest) = parameters[length..].strip_prefix('m') {
                remaining = rest;
                continue;
            }
        }
        if let Some(character) = remaining.chars().next() {
            result.push(character);
            remaining = &remaining[character.len_utf8()..];
        }
    }
    result
}

fn parse_go(text: &str) -> Result<Vec<TestCase>> {
    let mut cases = BTreeMap::<(String, String), TestCase>::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let event: Value =
            serde_json::from_str(line).context("Invalid or truncated go test -json event")?;
        let suite = event["Package"]
            .as_str()
            .context("Go test event has no package")?;
        let action = event["Action"]
            .as_str()
            .context("Go test event has no action")?;
        let name = event["Test"].as_str().unwrap_or("[package]");
        if !matches!(action, "run" | "output" | "pass" | "fail" | "skip") {
            continue;
        }
        let key = (suite.to_owned(), name.to_owned());
        ensure!(
            cases.contains_key(&key) || cases.len() < MAX_CASES,
            "Too many Go tests"
        );
        let case = cases.entry(key).or_insert_with(|| TestCase {
            suite: suite.into(),
            name: name.into(),
            outcome: TestOutcome::Incomplete,
            duration_ms: None,
            message: String::new(),
            file: None,
            line: None,
        });
        match action {
            "pass" => case.outcome = TestOutcome::Passed,
            "fail" => case.outcome = TestOutcome::Failed,
            "skip" => case.outcome = TestOutcome::Skipped,
            "output" => append_message(
                &mut case.message,
                event["Output"].as_str().unwrap_or_default(),
            ),
            _ => {}
        }
        case.duration_ms = event["Elapsed"]
            .as_f64()
            .map(|seconds| (seconds.max(0.) * 1000.) as u64)
            .or(case.duration_ms);
    }
    // A package failure summarizes failed tests. Keep it only when it describes
    // an independent failure, such as compilation or TestMain teardown.
    let suites = cases
        .keys()
        .filter(|(_, name)| name != "[package]")
        .map(|(suite, _)| suite.clone())
        .collect::<std::collections::BTreeSet<_>>();
    let failed_suites = cases
        .values()
        .filter(|case| case.name != "[package]" && case.outcome == TestOutcome::Failed)
        .map(|case| case.suite.clone())
        .collect::<std::collections::BTreeSet<_>>();
    Ok(cases
        .into_values()
        .filter(|case| {
            case.name != "[package]"
                || !suites.contains(&case.suite)
                || (case.outcome == TestOutcome::Failed && !failed_suites.contains(&case.suite))
        })
        .collect())
}

fn parse_jest(text: &str) -> Result<Vec<TestCase>> {
    let report: Value = serde_json::from_str(text)?;
    let suites = report["testResults"]
        .as_array()
        .context("No Jest/Vitest testResults")?;
    let mut cases = Vec::new();
    for suite in suites {
        let file = suite["name"].as_str().map(PathBuf::from);
        for test in suite["assertionResults"]
            .as_array()
            .context("Missing assertionResults")?
        {
            let outcome = match test["status"].as_str() {
                Some("passed") => TestOutcome::Passed,
                Some("failed") => TestOutcome::Failed,
                Some("pending" | "skipped" | "todo" | "disabled") => TestOutcome::Skipped,
                _ => TestOutcome::Incomplete,
            };
            let mut message = String::new();
            if let Some(messages) = test["failureMessages"].as_array() {
                for value in messages {
                    append_message(&mut message, value.as_str().unwrap_or_default());
                }
            }
            cases.push(TestCase {
                suite: suite["name"].as_str().unwrap_or_default().into(),
                name: test["fullName"]
                    .as_str()
                    .or_else(|| test["title"].as_str())
                    .context("Test has no name")?
                    .into(),
                outcome,
                duration_ms: test["duration"].as_f64().map(|value| value.max(0.) as u64),
                message,
                file: file.clone(),
                line: test["location"]["line"]
                    .as_u64()
                    .and_then(|line| line.try_into().ok()),
            });
            ensure!(cases.len() <= MAX_CASES, "Too many JS tests");
        }
        if suite["status"] == "failed"
            && suite["assertionResults"]
                .as_array()
                .is_some_and(Vec::is_empty)
        {
            let mut message = String::new();
            append_message(
                &mut message,
                suite["message"]
                    .as_str()
                    .unwrap_or("Test suite failed before collecting tests"),
            );
            cases.push(TestCase {
                suite: suite["name"].as_str().unwrap_or_default().into(),
                name: "[suite]".into(),
                outcome: TestOutcome::Failed,
                duration_ms: None,
                message,
                file,
                line: None,
            });
        }
    }
    Ok(cases)
}

fn parse_junit(text: &str) -> Result<Vec<TestCase>> {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_str(text);
    let mut cases = Vec::new();
    let mut current: Option<TestCase> = None;
    let mut message_depth = 0u32;
    let mut depth = 0u32;
    loop {
        let event = reader.read_event()?;
        let empty = matches!(&event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                if !empty {
                    depth += 1;
                }
                let name = element.local_name();
                let mut attributes = BTreeMap::new();
                for attribute in element.attributes() {
                    let attribute = attribute?;
                    attributes.insert(
                        String::from_utf8_lossy(attribute.key.as_ref()).into_owned(),
                        attribute
                            .decoded_and_normalized_value(
                                quick_xml::XmlVersion::Implicit1_0,
                                reader.decoder(),
                            )?
                            .into_owned(),
                    );
                }
                if name.as_ref() == b"testcase" {
                    ensure!(current.is_none(), "Nested JUnit testcase");
                    ensure!(cases.len() < MAX_CASES, "Too many JUnit tests");
                    let case = TestCase {
                        suite: attributes.get("classname").cloned().unwrap_or_default(),
                        name: attributes
                            .get("name")
                            .cloned()
                            .context("JUnit testcase has no name")?,
                        outcome: TestOutcome::Passed,
                        duration_ms: attributes
                            .get("time")
                            .and_then(|time| time.parse::<f64>().ok())
                            .map(|seconds| (seconds.max(0.) * 1000.) as u64),
                        message: String::new(),
                        file: attributes.get("file").map(PathBuf::from),
                        line: attributes.get("line").and_then(|line| line.parse().ok()),
                    };
                    if empty {
                        cases.push(case);
                    } else {
                        current = Some(case);
                    }
                } else if let Some(case) = current.as_mut() {
                    match name.as_ref() {
                        b"failure" | b"error" => case.outcome = TestOutcome::Failed,
                        b"skipped" => case.outcome = TestOutcome::Skipped,
                        _ => continue,
                    }
                    if let Some(message) = attributes.get("message") {
                        append_message(&mut case.message, message);
                        append_message(&mut case.message, "\n");
                    }
                    if !empty {
                        message_depth = depth;
                    }
                }
            }
            Event::End(element) => {
                if element.local_name().as_ref() == b"testcase" {
                    let case = current.take().context("Unexpected testcase end")?;
                    cases.push(case);
                }
                if message_depth == depth {
                    message_depth = 0;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Text(text) if message_depth > 0 => {
                if let Some(case) = current.as_mut() {
                    append_message(
                        &mut case.message,
                        &text.xml_content(quick_xml::XmlVersion::Implicit1_0)?,
                    );
                }
            }
            Event::CData(text) if message_depth > 0 => {
                if let Some(case) = current.as_mut() {
                    append_message(&mut case.message, &text.decode()?);
                }
            }
            Event::GeneralRef(reference) if message_depth > 0 => {
                let encoded = format!("&{};", reference.decode()?);
                let decoded = quick_xml::escape::unescape(&encoded)?;
                if let Some(case) = current.as_mut() {
                    append_message(&mut case.message, &decoded);
                }
            }
            Event::DocType(_) => bail!("DTD is not supported in test reports"),
            Event::Eof => {
                ensure!(current.is_none() && depth == 0, "Truncated JUnit report");
                break;
            }
            _ => {}
        }
    }
    Ok(cases)
}

fn infer_test_source(case: &mut TestCase) {
    if case.file.is_some() && case.line.is_some() {
        return;
    }
    // pytest's default xUnit2 report omits file/line attributes. Node's JUnit
    // reporter includes file, but puts the assertion line only in its stack.
    for line in case.message.lines() {
        let line = line.trim();
        if case.file.is_none()
            && let Some(frame) = line.strip_prefix("at ")
            && let Some(frame) = frame.strip_prefix(&format!("{}.", case.suite))
            && let Some((_, source)) = frame
                .strip_suffix(')')
                .and_then(|frame| frame.split_once('('))
        {
            let location = PathWithPosition::parse_str(source);
            if let Some(row) = location.row.filter(|row| *row > 0)
                && location.path.components().count() == 1
                && matches!(
                    location
                        .path
                        .extension()
                        .and_then(|extension| extension.to_str()),
                    Some("java" | "kt")
                )
                && case.suite.split('.').all(|part| {
                    !part.is_empty()
                        && part.chars().all(|character| {
                            character.is_alphanumeric() || matches!(character, '_' | '$')
                        })
                })
            {
                let package = case
                    .suite
                    .rsplit_once('.')
                    .map(|(package, _)| package.replace('.', "/"))
                    .unwrap_or_default();
                case.file = Some(PathBuf::from(package).join(location.path));
                case.line = Some(row);
                return;
            }
        }
        let candidate = if let Some(frame) = line.strip_prefix("at ") {
            frame
                .strip_suffix(')')
                .and_then(|frame| frame.split_once(" (").map(|(_, location)| location))
                .unwrap_or(frame)
        } else {
            line.split_once(": ")
                .map(|(location, _)| location)
                .unwrap_or(line)
        };
        let mut location = PathWithPosition::parse_str(candidate);
        let Some(row) = location.row.filter(|row| *row > 0) else {
            continue;
        };
        if let Some(url) = location
            .path
            .to_str()
            .filter(|path| path.starts_with("file://"))
        {
            let Ok(url) = url::Url::parse(url) else {
                continue;
            };
            // Test reports may be remote; never turn a remote host into a UNC connection.
            if url.host_str().is_some_and(|host| host != "localhost") {
                continue;
            }
            let Ok(file) = url.to_file_path() else {
                continue;
            };
            location.path = file;
        }
        let path = location.path.to_string_lossy();
        if path.contains("://") || path.contains(['<', '>']) || path.chars().any(char::is_control) {
            continue;
        }
        if !matches!(
            location
                .path
                .extension()
                .and_then(|extension| extension.to_str()),
            Some("py" | "pyi" | "js" | "cjs" | "mjs" | "jsx" | "ts" | "tsx" | "vue" | "go")
        ) {
            continue;
        }
        if let Some(file) = &case.file
            && file.to_string_lossy().replace('\\', "/") != path.replace('\\', "/")
        {
            continue;
        }
        case.file.get_or_insert(location.path);
        case.line.get_or_insert(row);
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colored_reports_preserve_text_and_source_location() {
        let cases = parse_test_report(
            TestReportFormat::Junit,
            br##"<testsuite><testcase name="greeting"><failure message="#x1B[91mexpected#x1B[0m">#x1B[39;49;00mtest_greeting.py:5: AssertionError
literal #x1B and incomplete #x1B[91</failure></testcase></testsuite>"##,
        )
        .unwrap();
        assert_eq!(cases[0].file, Some(PathBuf::from("test_greeting.py")));
        assert_eq!(cases[0].line, Some(5));
        assert_eq!(
            cases[0].message,
            "expected\ntest_greeting.py:5: AssertionError\nliteral #x1B and incomplete #x1B[91"
        );
        assert_eq!(
            strip_report_colors("\u{1b}[38:2:1:2:3m中文\u{1b}[m #x1b[32m✓#x1b[0m"),
            "中文 ✓"
        );
    }

    #[test]
    fn go_results_preserve_failure_skip_and_cancellation() {
        let text = concat!(
            "{\"Action\":\"run\",\"Package\":\"p\",\"Test\":\"A\"}\n",
            "{\"Action\":\"fail\",\"Package\":\"p\",\"Test\":\"A\",\"Elapsed\":0.5}\n",
            "{\"Action\":\"skip\",\"Package\":\"p\",\"Test\":\"B\"}\n",
            "{\"Action\":\"run\",\"Package\":\"p\",\"Test\":\"C\"}\n"
        );
        let report = TestRunReport::finish(
            "Go".into(),
            None,
            None,
            true,
            parse_test_report(TestReportFormat::GoJson, text.as_bytes()),
        );
        assert_eq!(report.outcome, TestOutcome::Cancelled);
        assert_eq!(
            report
                .cases
                .iter()
                .map(|case| case.outcome)
                .collect::<Vec<_>>(),
            [
                TestOutcome::Failed,
                TestOutcome::Skipped,
                TestOutcome::Cancelled
            ]
        );
        assert_eq!(report.cases[0].duration_ms, Some(500));
    }

    #[test]
    fn go_package_failure_does_not_double_count_an_assertion() {
        let events = concat!(
            "{\"Action\":\"output\",\"Package\":\"p\",\"Test\":\"TestGreeting\",\"Output\":\"    main_test.go:7: unexpected greeting\\n\"}\n",
            "{\"Action\":\"fail\",\"Package\":\"p\",\"Test\":\"TestGreeting\"}\n",
            "{\"Action\":\"fail\",\"Package\":\"p\"}\n",
            "{\"Action\":\"fail\",\"Package\":\"build_failure\"}\n",
            "{\"Action\":\"pass\",\"Package\":\"teardown_failure\",\"Test\":\"TestSuccess\"}\n",
            "{\"Action\":\"fail\",\"Package\":\"teardown_failure\"}\n"
        );
        let cases = parse_test_report(TestReportFormat::GoJson, events.as_bytes()).unwrap();
        assert_eq!(cases.len(), 4);
        assert_eq!(
            cases
                .iter()
                .filter(|case| case.outcome == TestOutcome::Failed)
                .count(),
            3
        );
        let case = cases
            .iter()
            .find(|case| case.name == "TestGreeting")
            .unwrap();
        assert_eq!(case.file, Some(PathBuf::from("main_test.go")));
        assert_eq!(case.line, Some(7));
        assert!(
            !cases
                .iter()
                .any(|case| case.suite == "p" && case.name == "[package]")
        );
    }

    #[test]
    fn junit_node_file_url_stack_preserves_assertion_line() {
        let file = PathBuf::from(if cfg!(windows) {
            r"C:\tests with spaces\test.mjs"
        } else {
            "/tests with spaces/test.mjs"
        });
        let url = url::Url::from_file_path(&file).unwrap();
        let xml = format!(
            r#"<testsuite><testcase name="fails" file="{}"><failure><![CDATA[
    at TestContext.<anonymous> ({url}:4:31)
]]></failure></testcase></testsuite>"#,
            file.display()
        );
        let cases = parse_test_report(TestReportFormat::Junit, xml.as_bytes()).unwrap();
        assert_eq!(cases[0].file, Some(file));
        assert_eq!(cases[0].line, Some(4));
    }

    #[test]
    fn junit_java_stack_uses_test_class_instead_of_assertion_library() {
        let cases = parse_test_report(
            TestReportFormat::Junit,
            br#"<testsuite><testcase name="greeting" classname="demo.MainTest"><failure><![CDATA[
    at org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:1)
    at demo.MainTest.greeting(MainTest.java:6)
]]></failure></testcase></testsuite>"#,
        )
        .unwrap();
        assert_eq!(cases[0].file, Some(PathBuf::from("demo/MainTest.java")));
        assert_eq!(cases[0].line, Some(6));
    }

    #[test]
    fn junit_source_does_not_connect_to_file_url_hosts() {
        let cases = parse_test_report(TestReportFormat::Junit, br#"<testsuite><testcase name="remote"><failure>at Test.run (file://server/share/test.mjs:4:31)</failure></testcase></testsuite>"#).unwrap();
        assert_eq!(cases[0].file, None);
    }

    #[test]
    fn junit_distinguishes_empty_pass_failure_and_skip() {
        let cases = parse_test_report(TestReportFormat::Junit, br#"<testsuites><testsuite><testcase name="pass"/><testcase name="fail"><failure message="expected">details</failure></testcase><testcase name="skip"><skipped/></testcase></testsuite></testsuites>"#).unwrap();
        assert_eq!(
            cases.iter().map(|case| case.outcome).collect::<Vec<_>>(),
            [
                TestOutcome::Passed,
                TestOutcome::Failed,
                TestOutcome::Skipped
            ]
        );
        assert!(cases[1].message.contains("details"));
        assert!(
            parse_test_report(TestReportFormat::Junit, b"<testsuite><testcase name='x'>").is_err()
        );
        assert!(
            parse_test_report(TestReportFormat::Junit, b"<!DOCTYPE testsuite><testsuite/>")
                .is_err()
        );
    }

    #[test]
    fn failed_process_or_missing_report_cannot_be_success() {
        let cases = parse_test_report(TestReportFormat::JestJson, br#"{"testResults":[{"name":"a.ts","assertionResults":[{"fullName":"works","status":"passed"}]}]}"#).unwrap();
        assert_eq!(
            TestRunReport::finish("JS".into(), None, Some(1), false, Ok(cases)).outcome,
            TestOutcome::Failed
        );
        assert_eq!(
            TestRunReport::finish("Missing".into(), None, Some(0), false, Ok(vec![])).outcome,
            TestOutcome::Incomplete
        );
    }

    #[test]
    fn junit_pytest_tracebacks_supply_missing_source() {
        let cases = parse_test_report(TestReportFormat::Junit, br#"<testsuites><testsuite name="pytest"><testcase classname="test_sample" name="test_failure"><failure message="AssertionError: assert 'actual' == 'expected'">def test_failure():
&gt;       assert "actual" == "expected"
E       AssertionError: assert 'actual' == 'expected'

test_sample.py:11: AssertionError</failure></testcase><testcase name="test_skip"><skipped>tests/with space/test_sample.py:6: fixture skip</skipped></testcase></testsuite></testsuites>"#).unwrap();
        assert_eq!(cases[0].file, Some(PathBuf::from("test_sample.py")));
        assert_eq!(cases[0].line, Some(11));
        assert_eq!(
            cases[1].file,
            Some(PathBuf::from("tests/with space/test_sample.py"))
        );
        assert_eq!(cases[1].line, Some(6));
    }

    #[test]
    fn junit_node_stack_uses_the_reported_file() {
        let cases = parse_test_report(TestReportFormat::Junit, br#"<testsuites><testcase name="fails" file="C:\work (copy)\test_sample.cjs"><failure><![CDATA[
    at Test.run (node:internal/test_runner/test:1306:25)
    at unrelated (C:\work (copy)\helper.cjs:99:2)
    at TestContext.<anonymous> (C:\work (copy)\test_sample.cjs:5:28)
]]></failure></testcase></testsuites>"#).unwrap();
        assert_eq!(
            cases[0].file,
            Some(PathBuf::from(r"C:\work (copy)\test_sample.cjs"))
        );
        assert_eq!(cases[0].line, Some(5));
    }

    #[test]
    fn junit_source_inference_preserves_attributes_and_rejects_non_file_frames() {
        let cases = parse_test_report(TestReportFormat::Junit, br#"<testsuite><testcase name="explicit" file="chosen.ts" line="17"><failure>other.ts:3: AssertionError</failure></testcase><testcase name="unknown"><failure><![CDATA[
    at remote (https://example.invalid/test.js:12:8)
    at generated (<anonymous>:3:1)
    at runner (node:internal/test_runner/test:1306:25)
test.py:0: invalid line
]]></failure></testcase></testsuite>"#).unwrap();
        assert_eq!(cases[0].file, Some(PathBuf::from("chosen.ts")));
        assert_eq!(cases[0].line, Some(17));
        assert_eq!(cases[1].file, None);
        assert_eq!(cases[1].line, None);
    }
}
