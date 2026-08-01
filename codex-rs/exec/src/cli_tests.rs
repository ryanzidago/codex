use super::*;
use pretty_assertions::assert_eq;

#[test]
fn resume_parses_prompt_after_global_flags() {
    const PROMPT: &str = "echo resume-with-global-flags-after-subcommand";
    let cli = Cli::parse_from([
        "codex-exec",
        "resume",
        "--last",
        "--json",
        "--model",
        "gpt-5.2-codex",
        "--dangerously-bypass-approvals-and-sandbox",
        "--skip-git-repo-check",
        "--ephemeral",
        "--ignore-user-config",
        "--ignore-rules",
        PROMPT,
    ]);

    assert!(cli.ephemeral);
    assert!(cli.ignore_user_config);
    assert!(cli.ignore_rules);
    let Some(Command::Resume(args)) = cli.command else {
        panic!("expected resume command");
    };
    let effective_prompt = args.prompt.clone().or_else(|| {
        if args.last {
            args.session_id.clone()
        } else {
            None
        }
    });
    assert_eq!(effective_prompt.as_deref(), Some(PROMPT));
}

#[test]
fn resume_accepts_output_flags_after_subcommand() {
    const PROMPT: &str = "echo resume-with-output-file";
    let cli = Cli::parse_from([
        "codex-exec",
        "resume",
        "session-123",
        "-o",
        "/tmp/resume-output.md",
        "--output-schema",
        "/tmp/schema.json",
        PROMPT,
    ]);

    assert_eq!(
        cli.last_message_file,
        Some(PathBuf::from("/tmp/resume-output.md"))
    );
    assert_eq!(cli.output_schema, Some(PathBuf::from("/tmp/schema.json")));
    let Some(Command::Resume(args)) = cli.command else {
        panic!("expected resume command");
    };
    assert_eq!(args.session_id.as_deref(), Some("session-123"));
    assert_eq!(args.prompt.as_deref(), Some(PROMPT));
}

#[test]
fn parses_config_isolation_flags() {
    let cli = Cli::parse_from([
        "codex-exec",
        "--ignore-user-config",
        "--ignore-rules",
        "summarize",
    ]);

    assert!(cli.ignore_user_config);
    assert!(cli.ignore_rules);
}

#[test]
fn parses_goal_objective() {
    let cli = Cli::parse_from(["codex-exec", "--goal", "ship the release"]);

    assert_eq!(cli.goal.as_deref(), Some("ship the release"));
    assert_eq!(cli.prompt, None);
    assert!(cli.command.is_none());
}

#[test]
fn goal_conflicts_with_prompt_and_prompt_bound_inputs() {
    for conflicting_args in [
        vec!["--goal", "ship", "prompt"],
        vec!["--goal", "ship", "--ephemeral"],
    ] {
        let error = Cli::try_parse_from(std::iter::once("codex-exec").chain(conflicting_args))
            .expect_err("goal should conflict with prompt-bound input");

        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    let cli = Cli::parse_from(["codex-exec", "--goal", "ship", "--image", "/tmp/input.png"]);
    let error = cli
        .validate_goal_mode()
        .expect_err("goal should reject image input");
    assert_eq!(error, "--goal cannot be combined with --image");

    let cli = Cli::parse_from([
        "codex-exec",
        "--goal",
        "ship",
        "--output-schema",
        "/tmp/schema.json",
    ]);
    let error = cli
        .validate_goal_mode()
        .expect_err("goal should reject an output schema");
    assert_eq!(error, "--goal cannot be combined with --output-schema");
}

#[test]
fn goal_rejects_exec_subcommands() {
    for subcommand in ["resume", "review"] {
        let cli = Cli::parse_from(["codex-exec", "--goal", "ship", subcommand]);
        let error = cli
            .validate_goal_mode()
            .expect_err("goal should reject exec subcommands");

        assert_eq!(error, "--goal cannot be combined with an exec subcommand");
    }
}

#[test]
fn approve_for_me_flag_applies_to_resume_when_passed_at_exec_root() {
    for flag in ["--approve-for-me", "--not-so-yolo"] {
        let cli = Cli::parse_from(["codex-exec", flag, "resume", "--last"]);

        assert!(cli.auto_review);
    }
}

#[test]
fn approve_for_me_flag_conflicts_with_other_sandbox_modes() {
    for conflicting_args in [
        vec!["--sandbox", "read-only"],
        vec!["--dangerously-bypass-approvals-and-sandbox"],
    ] {
        let mut args = vec!["codex-exec", "--approve-for-me"];
        args.extend(conflicting_args);
        args.push("summarize");

        let error = Cli::try_parse_from(args).expect_err("flags should conflict");
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }
}
