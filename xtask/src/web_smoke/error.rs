//! Error type for browser-smoke scenarios, convertible into the shared
//! [`StepError`] contract every other xtask command reports through (see
//! `crate::process`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process::StepError;

/// Something that made a browser-smoke scenario fail (or a usage mistake in
/// its arguments), carrying enough context to report through the same
/// `StepError` contract as every `run_step`-driven command, even though a
/// scenario runs several steps (build, serve, launch, navigate, assert) that
/// don't each map onto a single child process.
#[derive(Debug)]
pub struct SmokeError {
    label: String,
    message: String,
    artifacts_dir: Option<PathBuf>,
}

impl SmokeError {
    /// A malformed `--scenario`/`--update-baselines` invocation -- no
    /// artifacts to point at, just the usage message.
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            label: "web-smoke: usage".to_string(),
            message: message.into(),
            artifacts_dir: None,
        }
    }

    /// A scenario step failed after doing real work; `artifacts_dir` is
    /// where its diagnostics (screenshot/console/network/server logs) were
    /// retained, so the failure message can point at them.
    pub fn scenario(
        label: impl Into<String>,
        message: impl Into<String>,
        artifacts_dir: PathBuf,
    ) -> Self {
        Self {
            label: label.into(),
            message: message.into(),
            artifacts_dir: Some(artifacts_dir),
        }
    }
}

impl std::fmt::Display for SmokeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(dir) = &self.artifacts_dir {
            write!(f, "\nartifacts: {}", dir.display())?;
        }
        Ok(())
    }
}

impl std::error::Error for SmokeError {}

/// Lets scenario code `?`-propagate a failed `run_step` call (e.g. `trunk
/// build --release`) directly as a `SmokeError`; `run_step` already wrote
/// its own artifact log under `target/xtask-artifacts/`, so that path is
/// reused instead of writing a second, redundant one.
impl From<StepError> for SmokeError {
    fn from(err: StepError) -> Self {
        match err {
            StepError::Spawn { label, source } => SmokeError {
                label,
                message: format!("failed to launch command: {source}"),
                artifacts_dir: None,
            },
            StepError::Failed {
                label,
                exit_code,
                artifact,
                ..
            } => SmokeError {
                label,
                message: format!(
                    "step failed (exit {}); full output retained at: {}",
                    exit_code
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "<signal>".to_string()),
                    artifact.display()
                ),
                artifacts_dir: artifact.parent().map(Path::to_path_buf),
            },
        }
    }
}

impl From<SmokeError> for StepError {
    fn from(err: SmokeError) -> Self {
        into_step_error_with_stderr(err, &mut std::io::stderr().lock())
    }
}

// Private diagnostic seam, not a new CLI/API. A broken stderr must never
// replace or swallow the original structured failure or its file evidence.
fn into_step_error_with_stderr(err: SmokeError, stderr: &mut impl std::io::Write) -> StepError {
    if err.label == "web-smoke: usage" {
        let _ = writeln!(stderr, "{err}");
    }
    // A scenario isn't a single child process, so there's no exit code
    // or `run_step`-written log -- write one synthetic log file so
    // `StepError`'s existing "full output retained at: <path>" Display
    // still points somewhere real, in the same `target/xtask-artifacts/`
    // convention every other command uses.
    let dir = err
        .artifacts_dir
        .clone()
        .unwrap_or_else(crate::process::artifacts_dir);
    let _ = std::fs::create_dir_all(&dir);
    let artifact = dir.join("web-smoke-failure.log");
    let _ = std::fs::write(&artifact, format!("{err}\n"));
    StepError::Failed {
        label: err.label,
        elapsed: Duration::ZERO,
        // Not a child process's real exit status -- but `main` maps any
        // `StepError` to `ExitCode::FAILURE` (1), so report that instead
        // of `None` (whose Display reads "<terminated by signal>", which
        // would be misleading for an assertion failure).
        exit_code: Some(1),
        artifact,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rff-usage-diagnostic-{}-{name}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct StderrProbe<'a> {
        artifact: &'a Path,
        bytes: Vec<u8>,
        broken: bool,
    }
    impl std::io::Write for StderrProbe<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            assert!(
                !self.artifact.exists(),
                "usage stderr must precede existing file write"
            );
            if self.broken {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn usage_message_is_emitted_verbatim_before_existing_artifact_write() {
        let dir = test_dir("message");
        let artifact = dir.join("web-smoke-failure.log");
        let mut err = SmokeError::usage(
            "synthetic original message — șț\nsecond line, not a reconstructed CI cause",
        );
        // Isolate original artifact IO in /tmp, without touching canonical logs.
        err.artifacts_dir = Some(dir.clone());
        let expected = format!("{err}\n");
        let mut stderr = StderrProbe {
            artifact: &artifact,
            bytes: Vec::new(),
            broken: false,
        };
        let result = into_step_error_with_stderr(err, &mut stderr);
        assert_eq!(
            String::from_utf8(stderr.bytes).unwrap(),
            expected,
            "old no-stderr conversion must fail with ZERO bytes"
        );
        assert_failure(result, "web-smoke: usage", &artifact);
        assert_eq!(std::fs::read_to_string(&artifact).unwrap(), expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn assert_failure(result: StepError, expected_label: &str, expected_artifact: &Path) {
        match result {
            StepError::Failed {
                label,
                elapsed,
                exit_code,
                artifact,
            } => {
                assert_eq!(label, expected_label);
                assert_eq!(elapsed, Duration::ZERO); // Existing synthetic contract, not stopwatch time.
                assert_eq!(exit_code, Some(1));
                assert_eq!(artifact, expected_artifact);
            }
            other => panic!("original failure classification changed: {other:?}"),
        }
    }

    #[test]
    fn broken_stderr_preserves_original_usage_failure_and_file_body() {
        let dir = test_dir("broken-stderr");
        let artifact = dir.join("web-smoke-failure.log");
        let mut err = SmokeError::usage("original reason survives BrokenPipe");
        err.artifacts_dir = Some(dir.clone());
        let expected = format!("{err}\n");
        let mut stderr = StderrProbe {
            artifact: &artifact,
            bytes: Vec::new(),
            broken: true,
        };
        let result = into_step_error_with_stderr(err, &mut stderr);
        assert_failure(result, "web-smoke: usage", &artifact);
        assert!(stderr.bytes.is_empty());
        assert_eq!(std::fs::read_to_string(&artifact).unwrap(), expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nonusage_scenario_error_has_no_new_stderr_and_original_file_contract() {
        let dir = test_dir("scenario-unchanged");
        let artifact = dir.join("web-smoke-failure.log");
        let err = SmokeError::scenario(
            "original scenario label",
            "unchanged scenario message",
            dir.clone(),
        );
        let expected = format!("{err}\n");
        let mut stderr = Vec::new();
        let result = into_step_error_with_stderr(err, &mut stderr);
        assert!(stderr.is_empty());
        assert_failure(result, "original scenario label", &artifact);
        assert_eq!(std::fs::read_to_string(&artifact).unwrap(), expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unavailable_artifact_sink_does_not_hide_already_emitted_usage_or_change_failure() {
        let dir = test_dir("unavailable-artifact");
        let not_dir = dir.join("ordinary-file-not-directory");
        std::fs::write(&not_dir, "unchanged existing file").unwrap();
        let artifact = not_dir.join("web-smoke-failure.log");
        let mut err = SmokeError::usage("original usage survives artifact IO failure");
        err.artifacts_dir = Some(not_dir.clone());
        let expected = format!("{err}\n");
        let mut stderr = StderrProbe {
            artifact: &artifact,
            bytes: Vec::new(),
            broken: false,
        };
        let result = into_step_error_with_stderr(err, &mut stderr);
        assert_eq!(String::from_utf8(stderr.bytes).unwrap(), expected);
        assert_failure(result, "web-smoke: usage", &artifact);
        assert!(!artifact.exists());
        assert_eq!(
            std::fs::read_to_string(not_dir).unwrap(),
            "unchanged existing file"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
