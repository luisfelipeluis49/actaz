import { useEffect, useState } from 'react';

import type { Calculation } from './CalculationTrail';

export type CalculationPreview =
    | { ready: false }
    | { ready: true; error: string }
    | { ready: true; court_ref?: string | null; calculation: Calculation };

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
            fetch(url, {
                headers: { Accept: 'application/json' },
                credentials: 'same-origin',
                signal: controller.signal,
            })
                .then((response) =>
                    response.ok
                        ? (response.json() as Promise<CalculationPreview>)
                        : { ready: true as const, error: 'Não foi possível calcular a prévia.' },
                )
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
