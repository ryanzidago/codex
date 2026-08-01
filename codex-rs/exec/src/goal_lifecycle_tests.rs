use super::*;

#[test]
fn active_goal_continues() {
    assert_eq!(
        disposition_for_status(Some(ThreadGoalStatus::Active)),
        GoalDisposition::Continue
    );
}

#[test]
fn completed_goal_exits_successfully() {
    assert_eq!(
        disposition_for_status(Some(ThreadGoalStatus::Complete)),
        GoalDisposition::ExitSuccess
    );
}

#[test]
fn non_successful_terminal_goals_exit_with_failure() {
    for status in [
        None,
        Some(ThreadGoalStatus::Paused),
        Some(ThreadGoalStatus::Blocked),
        Some(ThreadGoalStatus::UsageLimited),
        Some(ThreadGoalStatus::BudgetLimited),
    ] {
        assert_eq!(disposition_for_status(status), GoalDisposition::ExitFailure);
    }
}

#[test]
fn completed_turn_checks_the_goal_and_failed_or_interrupted_turns_fail() {
    assert_eq!(
        disposition_for_turn_status(TurnStatus::Completed),
        GoalTurnDisposition::CheckGoal
    );
    for status in [TurnStatus::Failed, TurnStatus::Interrupted] {
        assert_eq!(
            disposition_for_turn_status(status),
            GoalTurnDisposition::ExitFailure
        );
    }
    assert_eq!(
        disposition_for_turn_status(TurnStatus::InProgress),
        GoalTurnDisposition::Ignore
    );
}
