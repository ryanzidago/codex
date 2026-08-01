#![cfg(not(target_os = "windows"))]
#![allow(clippy::unwrap_used)]

use codex_protocol::ThreadId;
use codex_state::SqliteConfig;
use codex_state::StateRuntime;
use codex_state::ThreadGoalStatus;
use codex_utils_absolute_path::AbsolutePathBuf;
use core_test_support::responses;
use core_test_support::skip_if_no_network;
use core_test_support::test_codex_exec::test_codex_exec;
use pretty_assertions::assert_eq;
use serde_json::Value;
use wiremock::MockServer;

const OBJECTIVE: &str = "Demonstrate automatic goal continuation across two Codex turns.";

fn assistant_response(response_id: &str, message_id: &str, text: &str) -> String {
    responses::sse(vec![
        responses::ev_response_created(response_id),
        responses::ev_assistant_message(message_id, text),
        responses::ev_completed(response_id),
    ])
}

fn update_goal_response(response_id: &str, call_id: &str, status: &str) -> String {
    responses::sse(vec![
        responses::ev_response_created(response_id),
        responses::ev_function_call(
            call_id,
            "update_goal",
            &serde_json::json!({ "status": status }).to_string(),
        ),
        responses::ev_completed(response_id),
    ])
}

fn parse_jsonl(stdout: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("codex exec should emit valid JSONL"))
        .collect()
}

fn event_count(events: &[Value], event_type: &str) -> usize {
    events
        .iter()
        .filter(|event| event["type"] == event_type)
        .count()
}

fn agent_messages(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .filter(|event| event["type"] == "item.completed")
        .filter(|event| event["item"]["type"] == "agent_message")
        .filter_map(|event| event["item"]["text"].as_str())
        .collect()
}

fn turn_id(request: &responses::ResponsesRequest) -> String {
    let metadata = request
        .header("x-codex-turn-metadata")
        .expect("request should include turn metadata");
    serde_json::from_str::<Value>(&metadata).unwrap()["turn_id"]
        .as_str()
        .expect("turn metadata should include a turn id")
        .to_string()
}

fn session_id(events: &[Value]) -> String {
    events
        .iter()
        .find(|event| event["type"] == "thread.started")
        .and_then(|event| event["thread_id"].as_str())
        .expect("JSONL should include the session id")
        .to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ordinary_exec_without_a_goal_remains_single_turn() -> anyhow::Result<()> {
    skip_if_no_network!(Ok(()));

    let test = test_codex_exec();
    let server = MockServer::start().await;
    let response_mock = responses::mount_sse_sequence(
        &server,
        vec![assistant_response("ordinary", "ordinary-message", "DONE")],
    )
    .await;

    let output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--json")
        .arg("do one thing")
        .output()?;

    assert!(output.status.success());
    assert_eq!(response_mock.requests().len(), 1);
    let events = parse_jsonl(&output.stdout);
    assert_eq!(event_count(&events, "turn.started"), 1);
    assert_eq!(event_count(&events, "turn.completed"), 1);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_goal_ignores_noninteractive_stdin() -> anyhow::Result<()> {
    skip_if_no_network!(Ok(()));

    let test = test_codex_exec();
    let server = MockServer::start().await;
    let response_mock = responses::mount_sse_sequence(
        &server,
        vec![
            update_goal_response("complete-goal", "complete-goal-call", "complete"),
            assistant_response("goal-done", "goal-done-message", "DONE"),
        ],
    )
    .await;

    let output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--goal")
        .arg(OBJECTIVE)
        .write_stdin("DAGU_STDIN_MUST_BE_IGNORED")
        .output()?;

    assert!(output.status.success());
    let requests = response_mock.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|request| {
        request.body_contains_text(OBJECTIVE)
            && !request.body_contains_text("DAGU_STDIN_MUST_BE_IGNORED")
    }));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_mode_follows_automatic_turns_until_complete() -> anyhow::Result<()> {
    skip_if_no_network!(Ok(()));

    let test = test_codex_exec();
    let server = MockServer::start().await;
    let response_mock = responses::mount_sse_sequence(
        &server,
        vec![
            assistant_response("step-one", "step-one-message", "STEP_ONE"),
            update_goal_response("complete-goal", "complete-goal-call", "complete"),
            assistant_response("step-two", "step-two-message", "STEP_TWO"),
        ],
    )
    .await;
    let last_message_path = test.cwd_path().join("last-message.txt");

    let output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--json")
        .arg("--output-last-message")
        .arg(&last_message_path)
        .arg("--goal")
        .arg(OBJECTIVE)
        .output()?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "goal exec failed: {stderr}");

    let events = parse_jsonl(&output.stdout);
    assert_eq!(event_count(&events, "turn.started"), 2);
    assert_eq!(event_count(&events, "turn.completed"), 2);
    assert_eq!(agent_messages(&events), vec!["STEP_ONE", "STEP_TWO"]);
    assert_eq!(std::fs::read_to_string(&last_message_path)?, "STEP_TWO");

    let requests = response_mock.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].body_contains_text(OBJECTIVE));
    assert!(requests[1].body_contains_text(OBJECTIVE));
    assert!(requests[2].has_function_call("complete-goal-call"));
    let first_turn_id = turn_id(&requests[0]);
    let second_turn_id = turn_id(&requests[1]);
    assert_ne!(first_turn_id, second_turn_id);
    assert_eq!(second_turn_id, turn_id(&requests[2]));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_mode_preserves_human_output_across_turns() -> anyhow::Result<()> {
    skip_if_no_network!(Ok(()));

    let test = test_codex_exec();
    let server = MockServer::start().await;
    let _response_mock = responses::mount_sse_sequence(
        &server,
        vec![
            assistant_response("human-one", "human-one-message", "HUMAN_ONE"),
            update_goal_response("human-complete", "human-complete-call", "complete"),
            assistant_response("human-two", "human-two-message", "HUMAN_TWO"),
        ],
    )
    .await;

    let output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--goal")
        .arg(OBJECTIVE)
        .output()?;

    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "HUMAN_TWO\n");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("HUMAN_ONE"));
    assert!(stderr.contains("HUMAN_TWO"));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_mode_exits_non_zero_when_a_turn_fails() -> anyhow::Result<()> {
    skip_if_no_network!(Ok(()));

    let test = test_codex_exec();
    let server = responses::start_mock_server().await;
    let body = responses::sse(vec![serde_json::json!({
        "type": "response.failed",
        "response": {
            "id": "goal-turn-failed",
            "error": {"code": "server_error", "message": "synthetic goal failure"}
        }
    })]);
    responses::mount_sse_once(&server, body).await;

    test.cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--json")
        .arg("--goal")
        .arg(OBJECTIVE)
        .assert()
        .code(1);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn promptless_resume_follows_a_persisted_active_goal() -> anyhow::Result<()> {
    skip_if_no_network!(Ok(()));

    let test = test_codex_exec();
    let server = MockServer::start().await;
    let response_mock = responses::mount_sse_sequence(
        &server,
        vec![
            assistant_response("seed-thread", "seed-thread-message", "THREAD_SEEDED"),
            update_goal_response("resume-complete", "resume-complete-call", "complete"),
            assistant_response("resume-done", "resume-done-message", "RESUMED_DONE"),
        ],
    )
    .await;

    let seed_output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--json")
        .arg("create a resumable thread")
        .output()?;
    let seed_stderr = String::from_utf8_lossy(&seed_output.stderr);
    assert!(
        seed_output.status.success(),
        "seed exec failed: {seed_stderr}"
    );
    let seed_events = parse_jsonl(&seed_output.stdout);
    assert_eq!(event_count(&seed_events, "turn.started"), 1);
    assert_eq!(event_count(&seed_events, "turn.completed"), 1);
    assert_eq!(agent_messages(&seed_events), vec!["THREAD_SEEDED"]);
    let thread_id = ThreadId::from_string(&session_id(&seed_events))?;
    let state = StateRuntime::init(
        SqliteConfig::new_for_testing(AbsolutePathBuf::from_absolute_path(test.home_path())?),
        "openai".to_string(),
    )
    .await?;
    let goal = state
        .thread_goals()
        .replace_thread_goal(
            thread_id,
            OBJECTIVE,
            ThreadGoalStatus::Active,
            /*token_budget*/ None,
        )
        .await?;
    assert_eq!(goal.status, ThreadGoalStatus::Active);
    state.close().await;

    let resume_output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--json")
        .arg("resume")
        .arg(thread_id.to_string())
        .write_stdin("")
        .output()?;
    let resume_stderr = String::from_utf8_lossy(&resume_output.stderr);
    assert!(
        resume_output.status.success(),
        "promptless resume failed: {resume_stderr}"
    );
    let events = parse_jsonl(&resume_output.stdout);
    assert_eq!(event_count(&events, "turn.started"), 1);
    assert_eq!(event_count(&events, "turn.completed"), 1);
    assert_eq!(agent_messages(&events), vec!["RESUMED_DONE"]);
    assert_eq!(response_mock.requests().len(), 3);

    let state = StateRuntime::init(
        SqliteConfig::new_for_testing(AbsolutePathBuf::from_absolute_path(test.home_path())?),
        "openai".to_string(),
    )
    .await?;
    let goal = state
        .thread_goals()
        .get_thread_goal(thread_id)
        .await?
        .expect("resumed Goal should remain persisted");
    assert_eq!(goal.status, ThreadGoalStatus::Complete);
    state.close().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn promptless_resume_rejects_a_thread_without_an_active_goal() -> anyhow::Result<()> {
    skip_if_no_network!(Ok(()));

    let test = test_codex_exec();
    let server = MockServer::start().await;
    let response_mock = responses::mount_sse_sequence(
        &server,
        vec![assistant_response("seed", "seed-message", "SEEDED")],
    )
    .await;

    let seed_output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("--json")
        .arg("create a resumable thread")
        .output()?;
    assert!(seed_output.status.success());
    let thread_id = session_id(&parse_jsonl(&seed_output.stdout));

    let resume_output = test
        .cmd_with_server(&server)
        .arg("--skip-git-repo-check")
        .arg("resume")
        .arg(&thread_id)
        .write_stdin("")
        .output()?;

    assert_eq!(resume_output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&resume_output.stderr)
            .contains("resumed thread has no active goal")
    );
    assert_eq!(response_mock.requests().len(), 1);
    Ok(())
}
