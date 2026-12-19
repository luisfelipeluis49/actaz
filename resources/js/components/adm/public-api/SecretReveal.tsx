import { useEffect, useId, useRef, useState } from 'react';

import { publicApiText } from '../../../i18n/publicApi';
import { Button } from '../../ui';

const t = publicApiText.reveal;

async function copyText(value: string): Promise<boolean> {
    try {
        if (!navigator.clipboard?.writeText) {
            return false;
        }
        await navigator.clipboard.writeText(value);
        return true;
    } catch {
        return false;
    }
}

type Props = {
    /** The one-time secret flashed by the server; nothing renders without it. */
    secret: string | null;
    title: string;
    label: string;
    kind: 'token' | 'webhook';
};

/** Moves focus (and scroll) to the banner heading whenever a new secret is shown. */
function useFocusOnReveal(secret: string | null, hidden: string | null) {
    const ref = useRef<HTMLHeadingElement>(null);
    const visible = Boolean(secret) && hidden !== secret;
    useEffect(() => {
        if (!visible) return;
        ref.current?.focus();
        ref.current?.scrollIntoView?.({ block: 'nearest' });
    }, [secret, visible]);
    return ref;
}

/**
 * One-time secret banner. Solid, high-contrast surface (never glass) with a selectable monospace
 * value, a Copiar button that reports through an always-mounted polite live region, and Ocultar.
 */
export function SecretReveal({ secret, title, label, kind }: Props) {
    const [hidden, setHidden] = useState<string | null>(null);
    const [feedback, setFeedback] = useState('');
    const id = useId();
    const headingRef = useFocusOnReveal(secret, hidden);
    if (!secret || hidden === secret) {
        return null;
    }
    const onCopy = async () => setFeedback((await copyText(secret)) ? t.copied : t.copyFailed);
    const onHide = () => {
        setHidden(secret);
        setFeedback('');
    };
    return (
        <section
            aria-labelledby={`${id}-title`}
            data-reveal={kind}
            className="rounded-card border-2 border-warning bg-surface p-4 text-foreground shadow-elev-1"
        >
            <h2
                id={`${id}-title`}
                ref={headingRef}
                tabIndex={-1}
                className="font-serif text-lg text-foreground outline-none"
            >
                {title}
            </h2>
            <p
                role="note"
                className="mt-1 rounded-control bg-warning-subtle px-3 py-2 text-sm font-semibold text-warning-emphasis"
            >
                {t.warning}
            </p>
            <SecretValue id={`${id}-value`} label={label} secret={secret} />
            <RevealActions onCopy={onCopy} onHide={onHide} feedback={feedback} />
        </section>
    );
}

function SecretValue({ id, label, secret }: { id: string; label: string; secret: string }) {
    return (
        <>
            <p id={`${id}-label`} className="mt-3 text-sm font-medium text-foreground">
                {label}
            </p>
            <code
                id={id}
                data-secret
                className="mt-1 block rounded-control border border-border-strong bg-surface-subtle px-3 py-2 font-mono text-sm break-all text-foreground select-all"
            >
                {secret}
            </code>
        </>
    );
}

function RevealActions({ onCopy, onHide, feedback }: { onCopy: () => void; onHide: () => void; feedback: string }) {
    return (
        <div className="mt-3 flex flex-wrap items-center gap-2">
            <Button size="sm" onClick={onCopy} data-action="copy">
                {t.copy}
            </Button>
            <Button size="sm" variant="secondary" onClick={onHide} data-action="hide">
                {t.hide}
            </Button>
            <span role="status" aria-live="polite" className="text-sm font-medium text-foreground">
                {feedback}
            </span>
        </div>
    );
}
