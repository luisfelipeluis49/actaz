use super::*;

pub async fn approve_proposal(
    Authenticated(user): Authenticated<User>,
    Params((session_id, proposal_id)): Params<(i64, i64)>,
    connector_transport: Inject<dyn ConnectorTransport>,
    client: Client,
) -> laravel::Result<Response> {
    let (ctx, session) = owned_session(&user, session_id).await?;
    let proposal = find_session_proposal(ctx.firm.id, session.id, proposal_id).await?;

    Box::pin(proposals::approve_proposal_with_connector(
        &user,
        ctx.firm.id,
        proposal.id,
        Some(connector_transport.into()),
    ))
    .await?;
    let page = session_page(session.id).with("status", "Proposta aprovada e executada.");
    client
        .answer_run(&user, ctx.firm.id, proposal.run_id, StatusCode::OK, page)
        .await
}

pub async fn reject_proposal(
    Authenticated(user): Authenticated<User>,
    Params((session_id, proposal_id)): Params<(i64, i64)>,
    client: Client,
) -> laravel::Result<Response> {
    let (ctx, session) = owned_session(&user, session_id).await?;
    let proposal = find_session_proposal(ctx.firm.id, session.id, proposal_id).await?;

    proposals::reject_proposal(&user, ctx.firm.id, proposal.id).await?;
    let page = session_page(session.id).with("status", "Proposta rejeitada.");
    client
        .answer_run(&user, ctx.firm.id, proposal.run_id, StatusCode::OK, page)
        .await
}

async fn find_session_proposal(firm_id: i64, session_id: i64, proposal_id: i64) -> laravel::Result<AgentProposal> {
    AgentProposal::query()
        .filter(
            AgentProposal::firm_id.eq(firm_id)
                & AgentProposal::session_id.eq(session_id)
                & AgentProposal::id.eq(proposal_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
