use anyhow::{Context as _, Result, ensure};
use parking_lot::Mutex;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use task::test_report::{
    MAX_TEST_REPORT_BYTES, TestCase, TestReportConfig, TestReportFormat, parse_test_report,
};

/// Only allocated for tasks that explicitly request structured results.
pub(crate) struct TestCapture {
    config: TestReportConfig,
    path: Option<PathBuf>,
    before: BTreeMap<PathBuf, (u64, SystemTime)>,
    initial_error: Option<String>,
    stdout: Mutex<(Vec<u8>, bool)>,
}

impl TestCapture {
    pub fn new(config: TestReportConfig, cwd: Option<&Path>, remote: bool) -> Self {
        let path = config
            .path
            .as_ref()
            .map(|path| cwd.unwrap_or(Path::new(".")).join(path));
        let snapshot = if remote {
            Err(anyhow::anyhow!(
                "Structured reports for remote terminals are unavailable; see terminal output"
            ))
        } else if let Some(path) = &path {
            snapshot(path, config.format)
        } else if config.format != TestReportFormat::GoJson {
            Err(anyhow::anyhow!(
                "A report path is required for JUnit and Jest JSON"
            ))
        } else {
            Ok(BTreeMap::new())
        };
        let (before, initial_error) = match snapshot {
            Ok(before) => (before, None),
            Err(error) => (BTreeMap::new(), Some(format!("{error:#}"))),
        };
        Self {
            config,
            path,
            before,
            initial_error,
            stdout: Mutex::new((Vec::new(), false)),
        }
    }

    pub fn captures_stdout(&self) -> bool {
        self.path.is_none() && self.initial_error.is_none()
    }

    pub fn write_stdout(&self, bytes: &[u8]) {
        if !self.captures_stdout() {
            return;
        }
        let mut output = self.stdout.lock();
        let available = MAX_TEST_REPORT_BYTES.saturating_sub(output.0.len());
        output
            .0
            .extend_from_slice(&bytes[..bytes.len().min(available)]);
        output.1 |= available < bytes.len();
    }

    pub fn finish(&self) -> Result<Vec<TestCase>> {
        if let Some(error) = &self.initial_error {
            anyhow::bail!("{error}");
        }
        let Some(path) = &self.path else {
            let mut output = self.stdout.lock();
            ensure!(
                !output.1,
                "Test stdout exceeded 16 MiB; see terminal output"
            );
            let bytes = std::mem::take(&mut output.0);
            return parse_test_report(self.config.format, &bytes);
        };
        let after = snapshot(path, self.config.format)?;
        let mut remaining = MAX_TEST_REPORT_BYTES;
        let mut cases = Vec::new();
        for (file, identity) in after {
            if self.before.get(&file) == Some(&identity) {
                continue;
            }
            ensure!(
                identity.0 <= remaining as u64,
                "Combined test reports exceed 16 MiB"
            );
            // Bound reads even if a report grows between metadata and read.
            use std::io::Read as _;
            let mut bytes = Vec::new();
            fs::File::open(&file)?
                .take(remaining as u64 + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= remaining,
                "Combined test reports exceed 16 MiB"
            );
            remaining -= bytes.len();
            cases.extend(
                parse_test_report(self.config.format, &bytes)
                    .with_context(|| format!("Invalid report {}", file.display()))?,
            );
            ensure!(
                cases.len() <= 20_000,
                "Combined test reports exceed 20,000 cases"
            );
        }
        ensure!(
            !cases.is_empty(),
            "No new test report was produced; old reports were ignored. See terminal output"
        );
        Ok(cases)
    }
}

fn snapshot(root: &Path, format: TestReportFormat) -> Result<BTreeMap<PathBuf, (u64, SystemTime)>> {
    let pattern = root.to_string_lossy().replace('\\', "/");
    let wildcard = pattern.find(['*', '?', '[']);
    let matcher = wildcard
        .map(|_| {
            globset::GlobBuilder::new(&pattern)
                .literal_separator(true)
                .backslash_escape(false)
                .case_insensitive(cfg!(windows))
                .build()
                .map(|glob| glob.compile_matcher())
        })
        .transpose()?;
    let scan_root =
        wildcard.map(|index| PathBuf::from(&pattern[..pattern[..index].rfind('/').unwrap_or(0)]));
    let scan_root = scan_root.as_deref().unwrap_or(root);
    let mut files = BTreeMap::new();
    let mut pending = vec![(scan_root.to_path_buf(), 0)];
    let mut visited = 0;
    while let Some((path, depth)) = pending.pop() {
        visited += 1;
        ensure!(
            visited <= 20_000,
            "Report directory contains too many entries; choose a narrower report path"
        );
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        // Never follow links or junctions into unrelated files.
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            ensure!(depth < 20, "Report directory is too deeply nested");
            for entry in fs::read_dir(&path)? {
                let entry = entry?;
                if matcher.is_some()
                    && matches!(
                        entry.file_name().to_str(),
                        Some(
                            ".git" | ".hg" | ".svn" | "node_modules" | ".venv" | "venv" | ".gradle"
                        )
                    )
                {
                    continue;
                }
                pending.push((entry.path(), depth + 1));
            }
        } else if metadata.is_file() {
            let extension = match format {
                TestReportFormat::Junit => "xml",
                _ => "json",
            };
            let matches = matcher
                .as_ref()
                .map(|matcher| matcher.is_match(path.to_string_lossy().replace('\\', "/")))
                .unwrap_or_else(|| {
                    path == root || path.extension().is_some_and(|value| value == extension)
                });
            if matches {
                ensure!(files.len() < 512, "Too many report files");
                files.insert(path, (metadata.len(), metadata.modified()?));
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_module_globs_collect_only_fresh_matching_reports() {
        let directory = tempfile::tempdir().unwrap();
        for module in ["one", "nested/two"] {
            fs::create_dir_all(
                directory
                    .path()
                    .join(module)
                    .join("target/surefire-reports"),
            )
            .unwrap();
        }
        let capture = TestCapture::new(
            TestReportConfig {
                format: TestReportFormat::Junit,
                path: Some("**/target/surefire-reports/*.xml".into()),
            },
            Some(directory.path()),
            false,
        );
        for module in ["one", "nested/two"] {
            fs::write(
                directory
                    .path()
                    .join(module)
                    .join("target/surefire-reports/result.xml"),
                format!("<testsuite><testcase name='{module}'/></testsuite>"),
            )
            .unwrap();
        }
        fs::write(directory.path().join("pom.xml"), "not a test report").unwrap();
        assert_eq!(capture.finish().unwrap().len(), 2);
    }

    #[test]
    fn stale_reports_are_not_reused_and_new_results_are_read() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("results.xml");
        fs::write(&file, "<testsuite><testcase name='old'/></testsuite>").unwrap();
        let capture = TestCapture::new(
            TestReportConfig {
                format: TestReportFormat::Junit,
                path: Some("results.xml".into()),
            },
            Some(directory.path()),
            false,
        );
        assert!(capture.finish().unwrap_err().to_string().contains("No new"));
        fs::write(&file, "<testsuite><testcase name='new result'><failure>broken</failure></testcase></testsuite>").unwrap();
        let cases = capture.finish().unwrap();
        assert_eq!(cases[0].name, "new result");
        assert_eq!(cases[0].outcome, task::test_report::TestOutcome::Failed);
    }
}
