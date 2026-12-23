import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import type { NfsePreview } from './invoicing-types';
import { onRequestFailure } from './request-failure';

const t = text.nfse;

type Loaded = { preview: NfsePreview | null; error: string | null };

async function fetchPreview(invoiceId: number): Promise<Loaded> {
    try {
        const response = await fetch(`/erp/financeiro/faturamento/${invoiceId}/nfse/previa`, {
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
function emitPayload(preview: NfsePreview) {
    return {
        environment: preview.environment,
        settings_revision: preview.settings_revision,
        service_gross_cents: preview.service_gross_cents,
        iss_cents: preview.iss_cents,
        irrf_cents: preview.irrf_cents,
        csrf_cents: preview.csrf_cents,
        taker_digest: preview.taker_digest,
    };
}

function postEmission(
    invoiceId: number,
    preview: NfsePreview,
    on: { sent: () => void; failed: (messages: string[]) => void; done: () => void },
) {
    const broken = onRequestFailure(() => {
        on.failed([t.emitFailed]);
        on.done();
    });
    router.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/emissao`, emitPayload(preview), {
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
    async function load() {
        const mine = ++ticket.current;
        setLoading(true);
        const loaded = await fetchPreview(invoiceId);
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

export function useNfsePreview(invoiceId: number, onSent: () => void) {
    const { preview, loadError, loading, load, clear } = usePreviewLoad(invoiceId);
    const [serverErrors, setServerErrors] = useState<string[]>([]);
    const { run, sending } = useSingleFlight();
    const failed = (messages: string[]) => {
        setServerErrors(messages);
        void load();
    };
    const confirm = () => {
        if (!preview || loading) return;
        void run((done) => {
            setServerErrors([]);
            postEmission(invoiceId, preview, { sent: onSent, failed, done });
        });
    };
    const reset = () => {
        clear();
        setServerErrors([]);
    };
    return { preview, loadError, loading, serverErrors, sending, load, confirm, reset };
}

export type PreviewState = ReturnType<typeof useNfsePreview>;
