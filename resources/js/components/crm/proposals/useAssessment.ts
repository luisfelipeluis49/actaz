import { useEffect, useState } from 'react';

import { type Assessment, type Fee, proposalPath, type Reference } from './types';

/** What the server needs to judge a fee that was not saved. */
export const feeRequest = (fee: Fee, { service_uf, minimum_id }: Reference) =>
    JSON.stringify({ terms: { fee, service_uf, minimum_id } });

async function requestAssessment(opportunityId: number, body: string, signal: AbortSignal) {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    const response = await fetch(`${proposalPath(opportunityId)}/calculo`, {
        method: 'POST',
        headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
            'X-Requested-With': 'XMLHttpRequest',
            'X-XSRF-TOKEN': decodeURIComponent(cookie?.slice('XSRF-TOKEN='.length) ?? ''),
        },
        body,
        cache: 'no-store',
        signal,
    });
    return response.ok ? ((await response.json()) as Assessment) : null;
}

type Answer = { request: string; assessment: Assessment | null };

/**
 * The server's rules on a fee, asked again once the person stops typing. The last answer stays
 * until the next one, and is forgotten when there is nothing to ask.
 */
export function useAssessment(opportunityId: number, request: string | null) {
    const [answer, setAnswer] = useState<Answer>();
    if (request === null && answer) setAnswer(undefined);
    useEffect(() => {
        if (request === null) return undefined;
        const controller = new AbortController();
        const settle = (assessment: Assessment | null) => {
            if (!controller.signal.aborted) setAnswer({ request, assessment });
        };
        const ask = () => requestAssessment(opportunityId, request, controller.signal).then(settle, () => settle(null));
        const timer = window.setTimeout(ask, 300);
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [request, opportunityId]);
    const busy = request !== null && answer?.request !== request;
    return { assessment: answer?.assessment, busy, failed: !busy && answer?.assessment === null };
}
