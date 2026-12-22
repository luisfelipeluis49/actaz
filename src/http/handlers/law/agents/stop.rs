use super::*;
use crate::services::agent_run_control;

/// Stops a queued or running run. Works with the AI turned off too, so nobody is left with a run they can't end.
pub async fn stop_run(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    client: Client,
) -> laravel::Result<Response> {
    let (ctx, session) = owned_session(&user, session_id).await?;
    let run = find_own_run(ctx.firm.id, user.id, run_id).await?;
    if run.session_id != session.id {
        return Err(laravel::abort(404));
    }
    if !agent_run_control::stop_run(ctx.firm.id, user.id, run.id).await? {
        return Err(invalid_field(
            "run",
            "Esta execução não está em andamento e não pode ser interrompida.",
        ));
    }
    let page = session_page(session.id).with("status", "Execução interrompida.");
    client
        .answer_run(&user, ctx.firm.id, run.id, StatusCode::OK, page)
        .await
}
