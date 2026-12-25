import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import type { NfseNoteAnswers, NfsePreview } from './invoicing-types';
import { onRequestFailure } from './request-failure';

const t = text.nfse;

/** How payment and service relate in a sale to a public body; a person confirms it for each note. */
export type NfsePurchase = { kind: string; reference: string };
const PROPOSED_PURCHASE: NfsePurchase = { kind: '1', reference: '' };

const NO_ANSWERS: NfseNoteAnswers = { service_date: null, fixed_iss_form: null };

const sameAnswers = (one: NfseNoteAnswers, other: NfseNoteAnswers) =>
    one.service_date === other.service_date && one.fixed_iss_form === other.fixed_iss_form;

/** A day that is still being typed, or one the server would refuse, is not sent. */
export const dayFits = (day: string | null, range: { first: string; last: string } | null) =>
    day === null || range === null || (day >= range.first && day <= range.last);

type Loaded = { preview: NfsePreview | null; error: string | null };

function previewUrl(invoiceId: number, answers: NfseNoteAnswers) {
    const query = new URLSearchParams();
    for (const [name, value] of Object.entries(answers)) if (value) query.set(name, value);
    const suffix = query.size > 0 ? `?${query.toString()}` : '';
    return `/erp/financeiro/faturamento/${invoiceId}/nfse/previa${suffix}`;
}

async function fetchPreview(invoiceId: number, answers: NfseNoteAnswers): Promise<Loaded> {
    try {
        const response = await fetch(previewUrl(invoiceId, answers), {
            headers: { Accept: 'application/json' },
            credentials: 'same-origin',
        });
        if (!response.ok) return { preview: null, error: `${t.previewLoadError} (HTTP ${response.status})` };
        return { preview: (await response.json()) as NfsePreview, error: null };
    } catch {
        return { preview: null, error: t.previewLoadError };
    }
}

/** What the person confirms: the server refuses the emission if any of it has changed since. */
function emitPayload(preview: NfsePreview, purchase: NfsePurchase) {
    const { client_questions: client, note_questions: note, answers } = preview;
    return {
        environment: preview.environment,
        settings_revision: preview.settings_revision,
        service_gross_cents: preview.service_gross_cents,
        iss_cents: preview.iss_cents,
        irrf_cents: preview.irrf_cents,
        csll_cents: preview.csll_cents,
        csrf_cents: preview.csrf_cents,
        taker_digest: preview.taker_digest,
        ...(client.purchase && { purchase_kind: purchase.kind, purchase_reference: purchase.reference }),
        ...(note.service_date && answers.service_date && { service_date: answers.service_date }),
        ...(note.fixed_iss && answers.fixed_iss_form && { fixed_iss_form: answers.fixed_iss_form }),
        ...(note.late_notice && { late_notice_seen: true }),
    };
}

function postEmission(
    invoiceId: number,
    payload: ReturnType<typeof emitPayload>,
    on: { sent: () => void; failed: (messages: string[]) => void; done: () => void },
) {
    const broken = onRequestFailure(() => {
        on.failed([t.emitFailed]);
        on.done();
    });
    router.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/emissao`, payload, {
        preserveScroll: true,
        preserveState: true,
        onSuccess: on.sent,
        onError: (errors) => on.failed(Object.values(errors)),
        ...broken,
        onFinish: on.done,
    });
}

function usePreviewLoad(invoiceId: number) {
    const [result, setResult] = useState<Loaded>({ preview: null, error: null });
    const [loading, setLoading] = useState(false);
    /* Only the answer to the latest request counts; closing the dialog makes them all old. */
    const ticket = useRef(0);
    async function load(answers: NfseNoteAnswers) {
        const mine = ++ticket.current;
        setLoading(true);
        const loaded = await fetchPreview(invoiceId, answers);
        if (mine !== ticket.current) return;
        setResult(loaded);
        setLoading(false);
    }
    function clear() {
        ticket.current += 1;
        setResult({ preview: null, error: null });
        setLoading(false);
    }
    return { preview: result.preview, loadError: result.error, loading, load, clear };
}

/** Each answer changes the note, so the preview is calculated again. */
function useAnsweredPreview(invoiceId: number) {
    const { preview, loadError, loading, load: loadFor, clear } = usePreviewLoad(invoiceId);
    const [answers, setAnswers] = useState(NO_ANSWERS);
    /* A failed emission reloads from an older render, and must not bring its answers back. */
    const latest = useRef(NO_ANSWERS);
    const keep = (next: NfseNoteAnswers) => {
        latest.current = next;
        setAnswers(next);
    };
    const load = () => loadFor(latest.current);
    const answer = (change: Partial<NfseNoteAnswers>) => {
        const next = { ...latest.current, ...change };
        keep(next);
        if (dayFits(next.service_date, preview?.note_questions.service_date ?? null)) void load();
    };
    const reset = () => {
        clear();
        keep(NO_ANSWERS);
    };
    /** The person sees the note they are about to send. */
    const current = preview !== null && !loading && sameAnswers(preview.answers, answers);
    return { preview, loadError, loading, answers, current, load, answer, reset };
}

export function useNfsePreview(invoiceId: number, onSent: () => void) {
    const { reset: resetPreview, ...shown } = useAnsweredPreview(invoiceId);
    const { preview, current, load } = shown;
    const [serverErrors, setServerErrors] = useState<string[]>([]);
    const [purchase, setPurchase] = useState<NfsePurchase>(PROPOSED_PURCHASE);
    const { run, sending } = useSingleFlight();
    const failed = (messages: string[]) => {
        setServerErrors(messages);
        void load();
    };
    const confirm = () => {
        if (!preview || !current) return;
        void run((done) => {
            setServerErrors([]);
            postEmission(invoiceId, emitPayload(preview, purchase), { sent: onSent, failed, done });
        });
    };
    const reset = () => {
        resetPreview();
        setPurchase(PROPOSED_PURCHASE);
        setServerErrors([]);
    };
    return { ...shown, serverErrors, sending, purchase, setPurchase, confirm, reset };
}

export type PreviewState = ReturnType<typeof useNfsePreview>;
