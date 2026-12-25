import { useEffect, useState } from 'react';

import type { Calculation } from './CalculationTrail';

/** The deadline a new count would replace, as it is now (#519). */
export interface CurrentDeadline {
    fatal_deadline: string;
    /** Set when its date was informed by hand. */
    hand_basis: string | null;
    revision: string;
}

export type CalculationPreview =
    | { ready: false }
    | { ready: true; error: string }
    | { ready: true; court_ref?: string | null; current?: CurrentDeadline; calculation: Calculation };

export const PREVIEW_FAILED: CalculationPreview = { ready: true, error: 'Não foi possível calcular a prévia.' };

/** Asks the deadline engine for the calculation at `url`. */
export async function requestPreview(url: string, signal: AbortSignal): Promise<CalculationPreview> {
    const response = await fetch(url, {
        headers: { Accept: 'application/json' },
        credentials: 'same-origin',
        signal,
    });
    return response.ok ? ((await response.json()) as CalculationPreview) : PREVIEW_FAILED;
}

/**
 * Debounced (300 ms) JSON preview from the deadline engine. A `null` URL resets the preview; a new URL
 * aborts the request in flight. Network failures keep the last preview.
 */
export function useCalculationPreview(url: string | null): CalculationPreview {
    const [preview, setPreview] = useState<CalculationPreview>({ ready: false });

    useEffect(() => {
        if (url === null) {
            setPreview({ ready: false });
            return;
        }
        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            requestPreview(url, controller.signal)
                .then(setPreview)
                .catch(() => undefined);
        }, 300);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [url]);

    return preview;
}

/** The calculated fatal date of a ready preview, else `null`. */
export function previewFatalDate(preview: CalculationPreview): string | null {
    return preview.ready && 'calculation' in preview ? preview.calculation.fatal_date : null;
}
