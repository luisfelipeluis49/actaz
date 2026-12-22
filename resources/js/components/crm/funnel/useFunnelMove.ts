import { router } from '@inertiajs/react';
import { useState } from 'react';

import { conflictText, funnelText as text } from '../../../i18n/crm';
import { readConflictBlock } from '../ConflictResults';
import { comeFromLane, type Flight, focusCard, pickUp, putDown } from './travel';
import type { CardConflict, FunnelCard, MovePermissions, Stage } from './types';

type Loss = { card: FunnelCard; to: Stage; placed: boolean };

function useMoveState() {
    /** Where a card is shown while the server has not answered yet. */
    const [placed, setPlaced] = useState<{ card: number; stage: number } | null>(null);
    const [status, setStatus] = useState('');
    const [error, setError] = useState('');
    const [conflict, setConflict] = useState<CardConflict>(null);
    const [processing, setProcessing] = useState(false);
    const [loss, setLoss] = useState<Loss | null>(null);
    return {
        placed,
        setPlaced,
        status,
        setStatus,
        error,
        setError,
        conflict,
        setConflict,
        processing,
        setProcessing,
        loss,
        setLoss,
    };
}

type MoveState = ReturnType<typeof useMoveState>;

export function canMoveCard(permissions: MovePermissions, card: FunnelCard, from: Stage, to: Stage) {
    if (card.assistant_membership_id === permissions.assistant_member_id) {
        return from.id !== to.id && from.kind === 'open' && to.kind === 'open';
    }
    return (
        permissions.can_move &&
        from.id !== to.id &&
        (permissions.can_perform_legal_triage || (!from.lawyer_only && !to.lawyer_only)) &&
        (from.kind === 'open' || to.kind === 'open')
    );
}

function place(state: MoveState, card: FunnelCard, to: Stage, flight: Flight) {
    const change = () => state.setPlaced({ card: card.id, stage: to.id });
    putDown(flight, { card: card.id, stage: to.id, change });
    focusCard(card.id, to.id);
}

/** The card goes back to the lane it came from. */
function sendBack(state: MoveState, card: FunnelCard, from: Stage, done?: () => void) {
    const change = () => state.setPlaced(null);
    putDown(pickUp(card.id, from.id), { card: card.id, stage: card.stage_id, change, done });
    focusCard(card.id, card.stage_id);
}

type Request = { card: FunnelCard; to: Stage; reason?: string };

/** The server's answer to a move the board already shows. */
function answers(state: MoveState, { card, to, reason }: Request) {
    const refuse = () => {
        state.setLoss(null);
        sendBack(state, card, to);
    };
    return {
        onSuccess: () => {
            state.setPlaced(null);
            state.setLoss(null);
            state.setStatus(text.moved(card.title, to.name));
        },
        onError: (errors: Record<string, string>) => {
            state.setError(Object.values(errors).join(' '));
            if (reason) document.getElementById('funnel-loss-reason')?.focus();
            else sendBack(state, card, to);
        },
        onHttpException: (response: { status: number; data: unknown }) => {
            const report = response.status === 409 ? readConflictBlock(response.data) : null;
            if (!report) return refuse();
            state.setConflict({ cardId: card.id, report });
            // Its own room opens with what stands in the way and what can be done about it.
            sendBack(state, card, to, () => document.getElementById(`opportunity-${card.id}`)?.click());
            return false;
        },
        onNetworkError: () => {
            state.setError(conflictText.failed);
            refuse();
        },
        onFinish: () => state.setProcessing(false),
    };
}

function send(state: MoveState, request: Request) {
    const { card, to, reason } = request;
    state.setStatus('');
    state.setError('');
    state.setConflict(null);
    state.setProcessing(true);
    router.patch(
        `/erp/crm/funil/oportunidades/${card.id}/etapa`,
        { stage_id: to.id, loss_reason: reason ?? null },
        { preserveScroll: true, preserveState: true, ...answers(state, request) },
    );
}

/** Stage moves for the funnel board: permissions, the PATCH visit, the reason of a loss and the way back. */
export function useFunnelMove(all: FunnelCard[], stages: Stage[], permissions: MovePermissions) {
    const state = useMoveState();
    const { placed, processing, loss } = state;
    const cards = all.map((card) => (card.id === placed?.card ? { ...card, stage_id: placed.stage } : card));

    function targetsOf(card: FunnelCard): Stage[] {
        const from = stages.find((stage) => stage.id === card.stage_id);
        return from ? stages.filter((to) => canMoveCard(permissions, card, from, to)) : [];
    }

    /** `dropped`: the card is already in the air, in the person's hand. */
    function requestMove(card: FunnelCard, to: Stage, dropped?: { flight: Flight }) {
        const asksWhy = to.kind === 'lost';
        if (asksWhy && dropped) comeFromLane(to.id);
        if (asksWhy) state.setLoss({ card, to, placed: dropped !== undefined });
        if (dropped || !asksWhy) place(state, card, to, dropped ? dropped.flight : pickUp(card.id, card.stage_id));
        if (!asksWhy) send(state, { card, to });
    }

    function submitLoss(reason: string) {
        if (!loss || !reason || processing) return;
        const { card, to } = loss;
        if (!loss.placed) place(state, card, to, pickUp(card.id, card.stage_id));
        state.setLoss({ card, to, placed: true });
        send(state, { card, to, reason });
    }

    function cancelLoss() {
        if (processing) return;
        state.setLoss(null);
        state.setError('');
        if (loss?.placed) sendBack(state, loss.card, loss.to);
    }

    const forgetConflict = (id: number) => state.setConflict((last) => (last?.cardId === id ? null : last));
    return { ...state, cards, targetsOf, requestMove, submitLoss, cancelLoss, forgetConflict };
}

export type FunnelMove = ReturnType<typeof useFunnelMove>;
