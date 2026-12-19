import { useEffect, useState } from 'react';

import CalculationTrail, { type Calculation } from '../deadlines/CalculationTrail';

export type Preview =
    | { ready: false }
    | { ready: true; error: string }
    | { ready: true; court_ref: string | null; calculation: Calculation };

const PREVIEW_ERROR = 'Não foi possível calcular a prévia.';

function fetchPreview(query: string, signal: AbortSignal): Promise<Preview> {
    return fetch(`/erp/juridico/prazos/calculo?${query}`, {
        headers: { Accept: 'application/json' },
        credentials: 'same-origin',
        signal,
    }).then((response) =>
        response.ok ? (response.json() as Promise<Preview>) : { ready: true as const, error: PREVIEW_ERROR },
    );
}

/**
 * Debounced (300 ms) preview from the server's deadline engine. `query` is the URL-encoded calculation request, or
 * `null` when the form is not ready yet. `resetWhenEmpty` clears a stale preview when `query` becomes `null`.
 */
export function useDeadlinePreview(query: string | null, resetWhenEmpty = true): Preview {
    const [preview, setPreview] = useState<Preview>({ ready: false });

    useEffect(() => {
        if (query === null) {
            if (resetWhenEmpty) setPreview({ ready: false });
            return undefined;
        }
        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            fetchPreview(query, controller.signal)
                .then(setPreview)
                .catch(() => undefined);
        }, 300);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [query, resetWhenEmpty]);

    return preview;
}

interface SectionProps {
    id: string;
    title: string;
    pending: string;
    preview: Preview;
}

/** Live region with the computed calculation trail (or why it is not there yet). */
export function PreviewSection({ id, title, pending, preview }: SectionProps) {
    return (
        <section aria-labelledby={id} aria-live="polite" className="flex flex-col gap-2">
            <h3 id={id} className="text-sm font-semibold text-foreground">
                {title}
            </h3>
            {!preview.ready && <p className="text-xs text-foreground-muted">{pending}</p>}
            {preview.ready && 'error' in preview && <p className="text-xs text-danger">{preview.error}</p>}
            {preview.ready && 'calculation' in preview && <CalculationTrail calculation={preview.calculation} />}
        </section>
    );
}

type RuleFields = { rule: string; title: string };

/** Switches the selected rule and pre-fills the deadline title with the rule's title. */
export function ruleChooser<T extends RuleFields>(
    rules: { code: string; title: string }[],
    setData: (update: (current: T) => T) => void,
) {
    return (code: string) => {
        const next = rules.find((r) => r.code === code);
        setData((current) => ({ ...current, rule: code, title: next?.title ?? current.title }));
    };
}
