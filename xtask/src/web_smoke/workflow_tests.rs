//! Structural policy checks, intentionally limited to this workflow's job layout.
//! GitHub remains the executor/validator of expressions; these tests pin the
//! failure guard and opt-in expressions, not an invented Actions interpreter.
use std::collections::BTreeMap;

use super::{SCENARIOS, build::Variant, scenario_variant};

const WORKFLOW: &str = include_str!("../../../.github/workflows/web-smoke.yml");

fn jobs() -> BTreeMap<&'static str, &'static str> {
    job_blocks(WORKFLOW)
}

fn job_blocks(workflow: &str) -> BTreeMap<&str, &str> {
    let text = workflow.split_once("\njobs:\n").unwrap().1;
    let mut offset = 0;
    let mut starts = Vec::new();
    for line in text.split_inclusive('\n') {
        if line.starts_with("  ") && !line.starts_with("   ") && line.trim().ends_with(':') {
            starts.push((line.trim().trim_end_matches(':'), offset));
        }
        offset += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, (name, start))| {
            (
                *name,
                &text[*start..starts.get(i + 1).map_or(text.len(), |(_, next)| *next)],
            )
        })
        .collect()
}

const PINNED_INSTALL: &str = "run: rustup toolchain install \"$RUSTUP_TOOLCHAIN\" --profile minimal --target wasm32-unknown-unknown";
const PINNED_VERIFY: &str = "    - name: Verify pinned Rust selection\n      run: |\n        rustc -Vv\n        cargo -V\n        test \"$RUSTUP_TOOLCHAIN\" = \"1.100.0\"\n        test \"$(rustc --version | cut -d ' ' -f 2)\" = \"$RUSTUP_TOOLCHAIN\"\n        test \"$(cargo --version | cut -d ' ' -f 2)\" = \"$RUSTUP_TOOLCHAIN\"\n";

// A narrow contract for this workflow's explicit job layout, not a YAML or
// Actions interpreter. Unknown setup/override layouts fail until reviewed.
fn exact_browser_rust(workflow: &str) -> Result<(), String> {
    let active = workflow
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let header = active.split_once("\njobs:\n").ok_or("missing jobs")?.0;
    if !header.contains("\nenv:\n  CARGO_TERM_COLOR: always\n  RUSTUP_TOOLCHAIN: \"1.100.0\"\n")
        || active.matches("RUSTUP_TOOLCHAIN:").count() != 1
    {
        return Err("missing exact shared Rust1.100.0 pin or shadow toolchain env".into());
    }
    for forbidden in [
        "CARGO:",
        "RUSTC:",
        "PATH:",
        "CARGO_HOME:",
        "RUSTUP_HOME:",
        "RUSTUP_TOOLCHAIN=",
        "CARGO=",
        "RUSTC=",
        "PATH=",
        "GITHUB_ENV",
        "GITHUB_PATH",
        "cargo +",
        "rustc +",
        "rustup default",
        "rustup override",
        "rustup update",
        "toolchain:",
    ] {
        if active.contains(forbidden) {
            return Err(format!(
                "unsupported compiler/selection override: {forbidden}"
            ));
        }
    }
    if active
        .lines()
        .any(|l| l.trim_start().starts_with("env:") && l.trim() != "env:")
    {
        return Err("dynamic/inline env requires explicit selection review".into());
    }
    let jobs = job_blocks(&active);
    if jobs.is_empty() {
        return Err("no browser jobs".into());
    }
    for (name, job) in jobs {
        let install = job
            .find(PINNED_INSTALL)
            .ok_or_else(|| format!("{name}: exact named install missing"))?;
        let cache = job
            .find("uses: Swatinem/rust-cache@v2")
            .ok_or_else(|| format!("{name}: cache layout changed"))?;
        let trunk = job
            .find("uses: taiki-e/install-action@v2.86.2")
            .ok_or_else(|| format!("{name}: Trunk setup changed"))?;
        let verify = job
            .find(PINNED_VERIFY)
            .ok_or_else(|| format!("{name}: bare executable selection checks missing"))?;
        let compile = job
            .find("cargo run --locked --package xtask -- web-smoke ")
            .ok_or_else(|| format!("{name}: Rust invocation layout changed"))?;
        if job.matches(PINNED_INSTALL).count() != 1
            || job.matches(PINNED_VERIFY).count() != 1
            || !(install < cache && cache < trunk && trunk < verify && verify < compile)
            || job.contains("rustup target add")
        {
            return Err(format!(
                "{name}: install/cache/Trunk/verify/compile ordering changed"
            ));
        }
        for (offset, _) in job.match_indices("uses: ") {
            let action = job[offset..]
                .lines()
                .next()
                .unwrap()
                .trim_start_matches("uses: ")
                .trim();
            if !matches!(
                action,
                "actions/checkout@v7"
                    | "mozilla-actions/sccache-action@v0.0.11"
                    | "Swatinem/rust-cache@v2"
                    | "taiki-e/install-action@v2.86.2"
                    | "actions/download-artifact@v8"
                    | "actions/upload-artifact@v7"
            ) {
                return Err(format!("{name}: unreviewed action chain"));
            }
            if (action.starts_with("mozilla-actions/")
                || action.starts_with("Swatinem/")
                || action.starts_with("taiki-e/"))
                && offset > verify
            {
                return Err(format!(
                    "{name}: PATH/cache setup after selection verification"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn browser_jobs_install_and_use_one_exact_rust_toolchain() {
    assert_eq!(exact_browser_rust(WORKFLOW), Ok(()));
}

#[test]
fn exact_rust_contract_rejects_moving_pins_shadow_environment_and_selectors() {
    for value in ["stable", "1.100", "1.100.1", "${{ matrix.toolchain }}"] {
        let mutant = WORKFLOW.replacen(
            "RUSTUP_TOOLCHAIN: \"1.100.0\"",
            &format!("RUSTUP_TOOLCHAIN: \"{value}\""),
            1,
        );
        assert!(
            exact_browser_rust(&mutant).is_err(),
            "accepted moving/different pin {value}"
        );
    }
    let missing = WORKFLOW.replace("  RUSTUP_TOOLCHAIN: \"1.100.0\"\n", "");
    assert!(exact_browser_rust(&missing).is_err());
    for override_line in [
        "    env:\n      RUSTUP_TOOLCHAIN: stable\n",
        "    env: {RUSTUP_TOOLCHAIN: stable}\n",
        "    env: ${{ matrix.environment }}\n",
        "    env:\n      CARGO: /other/cargo\n",
        "    env:\n      RUSTC: /other/rustc\n",
        "    env:\n      PATH: /other\n",
        "    env:\n      CARGO_HOME: /other\n",
        "    env:\n      RUSTUP_HOME: /other\n",
        "    - run: export RUSTUP_TOOLCHAIN=stable\n",
        "    - run: CARGO=/other/cargo cargo build\n",
        "    - run: RUSTC=/other/rustc cargo build\n",
        "    - run: PATH=/other cargo build\n",
        "    - run: echo unsafe >> $GITHUB_ENV\n",
        "    - run: echo unsafe >> $GITHUB_PATH\n",
        "    - run: cargo +stable build\n",
        "    - run: rustc +${{ matrix.version }} --version\n",
        "    - run: rustup default stable\n",
        "    - run: rustup override set stable\n",
        "    - run: rustup update stable\n",
    ] {
        let mutant = WORKFLOW.replacen("    steps:\n", &format!("{override_line}    steps:\n"), 1);
        assert!(
            exact_browser_rust(&mutant).is_err(),
            "accepted override {override_line}"
        );
    }
}

#[test]
fn every_browser_job_including_opt_ins_needs_named_install_and_post_setup_bare_checks() {
    let jobs = job_blocks(WORKFLOW);
    assert_eq!(jobs.len(), 16);
    for (name, job) in jobs {
        for (old, replacement) in [
            (
                PINNED_INSTALL,
                "run: rustup target add wasm32-unknown-unknown",
            ),
            (
                PINNED_INSTALL,
                "run: rustup toolchain install stable --profile minimal --target wasm32-unknown-unknown",
            ),
            (
                PINNED_INSTALL,
                "run: rustup toolchain install 1.100.1 --profile minimal --target wasm32-unknown-unknown",
            ),
            (
                PINNED_INSTALL,
                "run: rustup toolchain install ${{ matrix.version }} --profile minimal --target wasm32-unknown-unknown",
            ),
            (PINNED_VERIFY, ""),
            (
                "test \"$(cargo --version | cut -d ' ' -f 2)\"",
                "test \"$(rustup run 1.100.0 cargo --version | cut -d ' ' -f 2)\"",
            ),
            (
                "test \"$(rustc --version | cut -d ' ' -f 2)\"",
                "test \"$(rustup run 1.100.0 rustc --version | cut -d ' ' -f 2)\"",
            ),
        ] {
            assert!(job.contains(old));
            let mutant = WORKFLOW.replace(job, &job.replacen(old, replacement, 1));
            assert!(
                exact_browser_rust(&mutant).is_err(),
                "{name}: accepted missing/alternate install or bare checks"
            );
        }
        let early = job.replace(PINNED_VERIFY, "").replacen(
            "    - uses: actions/checkout@v7\n",
            &format!("    - uses: actions/checkout@v7\n{PINNED_VERIFY}"),
            1,
        );
        assert!(
            exact_browser_rust(&WORKFLOW.replace(job, &early)).is_err(),
            "{name}: verification before cache"
        );
        let late = format!("{}{PINNED_VERIFY}", job.replace(PINNED_VERIFY, ""));
        assert!(
            exact_browser_rust(&WORKFLOW.replace(job, &late)).is_err(),
            "{name}: verification after compile"
        );
        let late_install = format!(
            "{}      {PINNED_INSTALL}\n",
            job.replace(PINNED_INSTALL, "run: true")
        );
        assert!(
            exact_browser_rust(&WORKFLOW.replace(job, &late_install)).is_err(),
            "{name}: install after cache"
        );
    }
}

#[test]
fn exact_rust_contract_covers_new_jobs_and_rejects_unreviewed_action_or_matrix_chains() {
    for added in [
        "    - uses: dtolnay/rust-toolchain@stable\n",
        "    - uses: actions-rs/toolchain@v1\n      with:\n        toolchain: stable\n",
        "    - uses: ./.github/actions/floating-rust\n",
    ] {
        let mutant = WORKFLOW.replacen(
            "    - uses: actions/checkout@v7\n",
            &format!("    - uses: actions/checkout@v7\n{added}"),
            1,
        );
        assert!(
            exact_browser_rust(&mutant).is_err(),
            "accepted unreviewed action {added}"
        );
    }
    let late_setup = WORKFLOW.replacen(PINNED_VERIFY, &format!("{PINNED_VERIFY}    - uses: taiki-e/install-action@v2.86.2\n      with:\n        tool: other-rust\n"), 1);
    assert!(exact_browser_rust(&late_setup).is_err());
    let new_rust_job = format!(
        "{WORKFLOW}\n  future-rust-job:\n    steps:\n    - run: cargo run --package xtask\n"
    );
    assert!(
        exact_browser_rust(&new_rust_job).is_err(),
        "checked only the current consumer name list"
    );
    let matrix_shadow = WORKFLOW.replacen("    env:\n", "    env: ${{ matrix.environment }}\n", 1);
    assert!(exact_browser_rust(&matrix_shadow).is_err());
}

#[test]
fn two_same_run_producers_feed_the_existing_named_fanout_without_dependency_skips() {
    let jobs = jobs();
    let expected = [
        ("cold-menu", "cold-menu (desktop + phone)"),
        (
            "gold-journey",
            "gold-journey (1440x900 DPR-1 normal desktop; full matrix opt-in)",
        ),
        (
            "accessibility-settings-reload",
            "accessibility-settings-reload (a11y toggles persist + zoom permitted)",
        ),
        (
            "reduced-motion-fight",
            "reduced-motion-fight (loader CSS + parallax/shake/lunge suppression)",
        ),
        (
            "fight-palette-desktop",
            "fight-palette-desktop (descriptor-driven action bar fits the stage)",
        ),
        (
            "high-contrast",
            "high-contrast (persisted preference switches the palette, desktop + phone)",
        ),
        (
            "fight-palette-phone",
            "fight-palette-phone (category disclosure fits a 390x844 stage) [manual/full_matrix only]",
        ),
        (
            "fight-palette-accessible",
            "fight-palette-accessible (real-keyboard focus, disabled reasons, category-close recovery)",
        ),
        (
            "keyboard-accessibility",
            "keyboard-accessibility (keyboard-only nav + audio controls, every screen)",
        ),
        (
            "zoom-200",
            "zoom-200 (required screens playable at 200% desktop zoom) [manual/full_matrix only]",
        ),
        (
            "corrupt-save-recovery",
            "corrupt-save-recovery (Romanian recovery UI, run-snapshot-only quarantine)",
        ),
        (
            "touch-targets",
            "touch-targets (interactive targets meet 44x44 CSS px) [manual/full_matrix only]",
        ),
        (
            "save-reload",
            "save-reload (result -> shop -> real reload resumes at Shop, run values intact)",
        ),
        (
            "abandon-forfeit",
            "abandon-forfeit (Abandonează clears the run snapshot, disables Continuă)",
        ),
    ];
    assert_eq!(jobs.len(), expected.len() + 2);
    assert_eq!(WORKFLOW.matches(" --build ").count(), 2);
    for variant in [Variant::Production, Variant::Review] {
        let kind = variant.name();
        let producer = jobs[format!("build-{kind}").as_str()];
        assert!(producer.contains(&format!(
            "web-smoke --build {kind} --artifact-root target/web-smoke-bundles"
        )));
        assert!(producer.contains("uses: actions/upload-artifact@v7"));
        assert!(producer.contains("if-no-files-found: error"));
        assert!(!producer.contains("if: always()"));
        assert!(!producer.contains("--scenario"));
        assert!(producer.contains("name: Upload producer failure diagnosis\n      if: failure()"));
        assert!(producer.contains("path: target/xtask-artifacts/web-smoke-failure.log"));
        assert!(producer.contains("tail -n 40 target/xtask-artifacts/web-smoke-failure.log"));
        assert!(!producer.contains("printenv"));
        assert!(producer.contains(&format!(
            "name: web-smoke-bundle-{kind}-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}"
        )));
    }
    for (scenario, name) in expected {
        let job = jobs[scenario];
        let kind = scenario_variant(scenario).unwrap().name();
        assert!(
            job.contains(&format!("    name: {name}\n")),
            "changed check name: {scenario}"
        );
        assert!(job.contains(&format!("    needs: build-{kind}\n")));
        let opt_in = matches!(
            scenario,
            "fight-palette-phone" | "touch-targets" | "zoom-200"
        );
        let condition = if opt_in {
            "${{ !cancelled() && github.event_name == 'workflow_dispatch' && inputs.full_matrix }}"
        } else {
            "${{ !cancelled() }}"
        };
        assert!(job.contains(&format!("    if: {condition}\n")));
        assert!(job.contains(&format!(
            "if: needs.build-{kind}.result != 'success'\n      run: exit 1"
        )));
        assert!(job.contains("uses: actions/download-artifact@v8"));
        assert!(job.contains(&format!(
            "name: web-smoke-bundle-{kind}-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}"
        )));
        assert!(job.contains(&format!("path: target/web-smoke-bundles/{kind}/")));
        assert!(job.contains(&format!(
            "web-smoke --scenario {scenario} --artifact-root target/web-smoke-bundles"
        )));
        assert!(!job.contains(" --build "));
        for selector in [
            "run-id:",
            "repository:",
            "github-token:",
            "continue-on-error:",
        ] {
            assert!(
                !job.lines()
                    .any(|line| line.trim_start().starts_with(selector)),
                "active {selector} in {scenario}"
            );
        }
    }
    assert!(!WORKFLOW.contains("pull_request_target"));
}

#[test]
fn production_review_and_opt_in_policies_are_explicit() {
    for scenario in SCENARIOS {
        assert_eq!(
            scenario_variant(scenario).unwrap(),
            if matches!(*scenario, "cold-menu" | "accessibility-settings-reload") {
                Variant::Production
            } else {
                Variant::Review
            }
        );
    }
    assert!(scenario_variant("unknown").is_err());
    let jobs = jobs();
    for scenario in ["cold-menu", "gold-journey"] {
        assert!(jobs[scenario].contains("${{ github.event_name == 'workflow_dispatch' && inputs.strict_visual && '--strict-visual' || '' }}"));
    }
    assert!(jobs["gold-journey"].contains(
        "${{ github.event_name == 'workflow_dispatch' && inputs.full_matrix && '1' || '' }}"
    ));
    assert_eq!(WORKFLOW.matches("&& inputs.strict_visual").count(), 2);
}
