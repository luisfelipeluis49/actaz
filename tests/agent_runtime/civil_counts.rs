//! What the assistant says about a civil count in a criminal case (#519, ADR 0098).

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, LegalCase};
use app::services::agent_runtime::SubagentType;
use app::support::deadlines::{HandBasis, TriggerKind};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::setup_firm_and_admin;
use super::tools::{ToolCtx, run_tool, seed_running_subtask};

/// A civil count in a criminal case may be too late: the assistant must say so, never repeat the date alone (#519).
#[laravel::test]
async fn the_deadline_tool_marks_a_civil_count_in_a_criminal_case(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    for (area, marked) in [("direito-penal", true), ("direito-civil", false)] {
        let case = create!(LegalCase::factory() { firm_id: firm.id, practice_area: Some(area.to_string()) }).await?;
        create!(Deadline::factory() { firm_id: firm.id, legal_case_id: case.id, kind: "procedural" }).await?;
        let (run, subtask) = seed_running_subtask(&firm, &admin, case.id).await?;
        let ctx = ToolCtx {
            user: &admin,
            firm_id: firm.id,
            run_id: run.id,
            subtask_id: subtask.id,
            default_case_id: Some(case.id),
        };
        let args = json!({ "legal_case_id": case.id });
        let out = run_tool(&ctx, SubagentType::Prazos, area, "list_case_deadlines", args).await?;
        assert_eq!(
            out.result["deadlines"][0]["civil_count_in_criminal_case"], marked,
            "{area}"
        );
    }
    Ok(())
}

/// The flag follows the rule of the list on the page: a date from a decision is no count, and a filed deadline is done.
#[laravel::test]
async fn the_mark_follows_the_list_of_the_page(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let area = Some("direito-penal".to_string());
    let case = create!(LegalCase::factory() { firm_id: firm.id, practice_area: area }).await?;
    create!(Deadline::factory() { firm_id: firm.id, legal_case_id: case.id, title: "counted" }).await?;
    let (firm_id, legal_case_id) = (firm.id, case.id);
    create!(Deadline::factory() { firm_id, legal_case_id, hand_basis: Some(HandBasis::JudgeFixed) }).await?;
    create!(Deadline::factory() { firm_id, legal_case_id, workflow_status: Some(WorkflowStatus::Filed) }).await?;
    let backwards = Some(TriggerKind::BackwardFromEvent);
    create!(Deadline::factory() { firm_id, legal_case_id, trigger_kind: backwards }).await?;
    let (run, subtask) = seed_running_subtask(&firm, &admin, case.id).await?;
    let ctx = ToolCtx {
        user: &admin,
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        default_case_id: Some(case.id),
    };
    let args = json!({ "legal_case_id": case.id });
    let out = run_tool(&ctx, SubagentType::Prazos, "mark", "list_case_deadlines", args).await?;
    for row in out.result["deadlines"].as_array().expect("deadlines") {
        assert_eq!(row["civil_count_in_criminal_case"], row["title"] == "counted", "{row}");
    }
    Ok(())
}
