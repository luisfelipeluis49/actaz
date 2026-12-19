import { router } from '@inertiajs/react';
import { type FormEvent, useRef, useState } from 'react';
import { funnelText as text, type practiceAreas } from '../../i18n/crm';
import { usePendingFocus } from './focus';
import type { Stage } from './FunnelStages';
import { type ConflictBlock, readConflictBlock } from './OpportunityConflicts';

export interface FunnelCard {
    assistant_membership_id: number | null;
    id: number;
    contact_id: number;
    contact_name: string;
    title: string;
    stage_id: number;
    practice_area: keyof typeof practiceAreas;
    responsible_member_id: number | null;
    responsible_name: string | null;
    age_days: number;
    next_follow_up_on: string | null;
    follow_up_due: boolean;
    required_checklist_pending_count: number;
}

export type CardConflict = { cardId: number; report: ConflictBlock } | null;

export interface MovePermissions {
    can_move: boolean;
    assistant_member_id: number;
    can_perform_legal_triage: boolean;
}

function useMoveState() {
    const [status, setStatus] = useState('');
    const [error, setError] = useState('');
    const [conflict, setConflict] = useState<CardConflict>(null);
    const [processing, setProcessing] = useState(false);
    const [loss, setLoss] = useState<{ card: FunnelCard; to: Stage } | null>(null);
    const [reason, setReason] = useState('');
    const lossDialog = useRef<HTMLDialogElement>(null);
    const reasonControl = useRef<HTMLSelectElement>(null);
    const focusAfterRender = usePendingFocus();
    return {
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
        reason,
        setReason,
        lossDialog,
        reasonControl,
        focusAfterRender,
    };
}

type MoveState = ReturnType<typeof useMoveState>;

function patchStage(state: MoveState, card: FunnelCard, to: Stage, lossReason?: string) {
    const { lossDialog, reasonControl, focusAfterRender } = state;
    state.setStatus('');
    state.setError('');
    state.setConflict(null);
    state.setProcessing(true);
    router.patch(
        `/erp/crm/funil/oportunidades/${card.id}/etapa`,
        { stage_id: to.id, loss_reason: lossReason ?? null },
        {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => {
                if (lossDialog.current?.open) lossDialog.current.close();
                state.setStatus(text.moved(card.title, to.name));
                // The card's heading in its new column, or the column itself when a filter hides it.
                focusAfterRender([`opportunity-${card.id}`, `funnel-stage-${to.id}`]);
            },
            onError: (errors) => {
                state.setError(Object.values(errors).join(' '));
                if (lossDialog.current?.open) reasonControl.current?.focus();
                else focusAfterRender([`move-${card.id}-submit`, `move-${card.id}`]);
            },
            onHttpException: (response) => {
                const report = response.status === 409 ? readConflictBlock(response.data) : null;
                if (!report) return;
                state.setConflict({ cardId: card.id, report });
                focusAfterRender([`conflict-${card.id}`]);
                return false;
            },
            onFinish: () => state.setProcessing(false),
        },
    );
}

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

/** Stage moves for the funnel board: permissions, the PATCH visit, the loss-reason dialog and focus. */
export function useFunnelMove(permissions: MovePermissions) {
    const state = useMoveState();
    const canMove = (card: FunnelCard, from: Stage, to: Stage) => canMoveCard(permissions, card, from, to);

    function requestMove(card: FunnelCard, to: Stage) {
        if (state.processing) return;
        if (to.kind !== 'lost') return patchStage(state, card, to);
        state.setLoss({ card, to });
        state.setReason('');
        state.setError('');
        state.lossDialog.current?.showModal();
        state.reasonControl.current?.focus();
    }

    function submitLoss(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        if (state.loss && state.reason && !state.processing)
            patchStage(state, state.loss.card, state.loss.to, state.reason);
    }

    return { ...state, canMove, requestMove, submitLoss };
}

export type FunnelMove = ReturnType<typeof useFunnelMove>;
