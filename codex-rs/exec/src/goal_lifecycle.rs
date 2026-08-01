use codex_app_server_protocol::ThreadGoalStatus;
use codex_app_server_protocol::TurnStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoalDisposition {
    Continue,
    ExitSuccess,
    ExitFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoalTurnDisposition {
    CheckGoal,
    ExitFailure,
    Ignore,
}

pub(crate) fn disposition_for_status(status: Option<ThreadGoalStatus>) -> GoalDisposition {
    match status {
        Some(ThreadGoalStatus::Active) => GoalDisposition::Continue,
        Some(ThreadGoalStatus::Complete) => GoalDisposition::ExitSuccess,
        Some(
            ThreadGoalStatus::Paused
            | ThreadGoalStatus::Blocked
            | ThreadGoalStatus::UsageLimited
            | ThreadGoalStatus::BudgetLimited,
        )
        | None => GoalDisposition::ExitFailure,
    }
}

pub(crate) fn disposition_for_turn_status(status: TurnStatus) -> GoalTurnDisposition {
    match status {
        TurnStatus::Completed => GoalTurnDisposition::CheckGoal,
        TurnStatus::Failed | TurnStatus::Interrupted => GoalTurnDisposition::ExitFailure,
        TurnStatus::InProgress => GoalTurnDisposition::Ignore,
    }
}

#[cfg(test)]
#[path = "goal_lifecycle_tests.rs"]
mod tests;
