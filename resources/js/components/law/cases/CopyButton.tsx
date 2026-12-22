import { useEffect, useRef, useState } from 'react';

import { Swap } from '@/components/motion';

import { CheckIcon, CopyIcon } from './icons';

/** How long the check stays before the button offers the copy again. */
const DONE_MS = 1800;

/** Copies a number people type elsewhere; the icon turns into a check for a moment. */
export default function CopyButton({ value, label, done }: { value: string; label: string; done: string }) {
    const [copied, setCopied] = useState(false);
    const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
    useEffect(() => () => clearTimeout(timer.current), []);
    const copy = async () => {
        await navigator.clipboard.writeText(value);
        setCopied(true);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setCopied(false), DONE_MS);
    };
    return (
        <>
            <button
                type="button"
                aria-label={label}
                title={label}
                onClick={() => void copy()}
                className="ax-focus-ring inline-flex size-7 cursor-pointer items-center justify-center rounded-pill text-foreground-muted transition-colors hover:bg-foreground/7 hover:text-foreground"
            >
                <Swap value={copied}>
                    {copied ? <CheckIcon className="size-4 text-success" /> : <CopyIcon className="size-4" />}
                </Swap>
            </button>
            <span role="status" className="sr-only">
                {copied && done}
            </span>
        </>
    );
}
