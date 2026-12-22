import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type Dispatch, type RefObject, type SetStateAction, useEffect, useRef, useState } from 'react';

import {
    canSubmitSettlement,
    pendingSettlementPreview,
    settlePreviewResult,
} from '../../../lib/settlement-preview-state.js';
import { staying } from './forms/staying';
import { centsInput, parseBrlCents } from './money';
import type { ChargePreview, FinanceTitle, TitleAccount } from './titles-types';

export type SettleData = {
    account_id: string;
    principal_brl: string;
    acrescimo_brl: string;
    desconto_brl: string;
    paid_on: string;
};
export type SettleForm = InertiaFormProps<SettleData>;

type PreviewHandles = {
    settle: SettleForm;
    setPreview: Dispatch<SetStateAction<ChargePreview | undefined>>;
    setPreviewPending: Dispatch<SetStateAction<boolean>>;
    setPreviewError: Dispatch<SetStateAction<string | null>>;
    manualExtraOverride: RefObject<boolean>;
};

/** Puts the preview back into its "calculating" state and clears the suggested extra. */
function markPending(h: PreviewHandles) {
    const pending = pendingSettlementPreview();
    h.manualExtraOverride.current = false;
    h.setPreview(undefined);
    h.setPreviewPending(pending.pending);
    h.setPreviewError(pending.error);
    h.settle.setData('acrescimo_brl', pending.extraBrl);
}

function clearPreview(h: PreviewHandles) {
    h.setPreview(undefined);
    h.setPreviewError(null);
    h.setPreviewPending(false);
}

function applyPreview(h: PreviewHandles, calculated: ChargePreview) {
    h.setPreview(calculated);
    const result = settlePreviewResult({
        currentExtraBrl: h.settle.data.acrescimo_brl,
        previewExtraBrl: calculated.error ? '' : centsInput(calculated.extra_cents),
        previewError: calculated.error,
        manualOverride: h.manualExtraOverride.current,
    });
    h.settle.setData('acrescimo_brl', result.extraBrl);
    h.setPreviewError(result.error);
    h.setPreviewPending(result.pending);
}

function failPreview(h: PreviewHandles, error: unknown) {
    if (error instanceof DOMException && error.name === 'AbortError') return;
    const result = settlePreviewResult({
        currentExtraBrl: '',
        previewExtraBrl: '',
        previewError: 'Não foi possível calcular os encargos.',
        manualOverride: false,
    });
    h.setPreview(undefined);
    h.settle.setData('acrescimo_brl', result.extraBrl);
    h.setPreviewError(result.error);
    h.setPreviewPending(result.pending);
}

function requestPreview(h: PreviewHandles, titleId: number, principal: string, paidOn: string, signal: AbortSignal) {
    fetch(
        `/erp/financeiro/titulos/${titleId}/encargos?principal_cents=${principal}&paid_on=${encodeURIComponent(paidOn)}`,
        {
            credentials: 'same-origin',
            headers: { Accept: 'application/json' },
            signal,
        },
    )
        .then(async (response) => {
            if (!response.ok) throw new Error('preview');
            applyPreview(h, (await response.json()) as ChargePreview);
        })
        .catch((error: unknown) => failPreview(h, error));
}

function useSettleForm(
    title: FinanceTitle,
    accounts: TitleAccount[],
    chargePreview: ChargePreview | undefined,
    previewDate: string,
) {
    return useForm<SettleData>({
        account_id: String(title.default_account_id ?? accounts.find((a) => a.active)?.id ?? ''),
        principal_brl: centsInput(title.outstanding_cents),
        acrescimo_brl: chargePreview?.error ? '' : chargePreview ? centsInput(chargePreview.extra_cents) : '0,00',
        desconto_brl: '0,00',
        paid_on: previewDate,
    });
}

function usePreviewState(chargePreview: ChargePreview | undefined, initialPending: boolean) {
    const [preview, setPreview] = useState<ChargePreview | undefined>(chargePreview);
    const [previewPending, setPreviewPending] = useState(initialPending);
    const [previewError, setPreviewError] = useState<string | null>(chargePreview?.error ?? null);
    const manualExtraOverride = useRef(false);
    return {
        preview,
        previewPending,
        previewError,
        setPreview,
        setPreviewPending,
        setPreviewError,
        manualExtraOverride,
    };
}

type SettlementArgs = {
    title: FinanceTitle;
    accounts: TitleAccount[];
    chargePreview?: ChargePreview;
    previewDate: string;
    onSaved: () => void;
};

/**
 * Settlement form plus the live charge preview (correction, interest, multa) for receivables. The
 * preview is re-fetched whenever the principal or the payment date changes; a manual edit of the
 * extra amount is kept when the preview arrives.
 */
export function useSettlement({ title, accounts, chargePreview, previewDate, onSaved }: SettlementArgs) {
    const settle = useSettleForm(title, accounts, chargePreview, previewDate);
    const state = usePreviewState(chargePreview, title.kind === 'receber');
    const handles: PreviewHandles = { settle, ...state };
    useEffect(() => {
        if (title.kind !== 'receber') return;
        const principal = parseBrlCents(settle.data.principal_brl);
        if (!principal || !settle.data.paid_on) {
            clearPreview(handles);
            return;
        }
        const controller = new AbortController();
        markPending(handles);
        requestPreview(handles, title.id, principal, settle.data.paid_on, controller.signal);
        return () => controller.abort();
    }, [title.id, title.kind, settle.data.principal_brl, settle.data.paid_on]);
    function changePreviewInput(field: 'principal_brl' | 'paid_on', value: string) {
        if (title.kind === 'receber') markPending(handles);
        settle.setData(field, value);
    }
    function changeExtra(value: string) {
        state.manualExtraOverride.current = true;
        settle.setData('acrescimo_brl', value);
    }
    function submit() {
        if (!canSubmitSettlement(settle.processing, state.previewPending)) return;
        settle.post(`/erp/financeiro/titulos/${title.id}/baixas`, staying(onSaved));
    }
    return { settle, ...state, changePreviewInput, changeExtra, submit };
}

export type SettlementState = ReturnType<typeof useSettlement>;
