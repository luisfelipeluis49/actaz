/** Decorative close (×) glyph; the button around it carries the accessible name. */
export function CloseIcon({ className = 'size-4' }: { className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={className}
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
        >
            <path d="M6 6l12 12M18 6 6 18" strokeLinecap="round" />
        </svg>
    );
}

/** Three dots: "there are more actions here". The button around it carries the accessible name. */
export function MoreIcon({ className = 'size-4' }: { className?: string }) {
    return (
        <svg aria-hidden="true" viewBox="0 0 24 24" className={className} fill="currentColor">
            <circle cx="5" cy="12" r="1.8" />
            <circle cx="12" cy="12" r="1.8" />
            <circle cx="19" cy="12" r="1.8" />
        </svg>
    );
}

/** An "i" in a circle: "there is an explanation here". The button around it carries the accessible name. */
export function InfoIcon({ className = 'size-4' }: { className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={className}
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
        >
            <circle cx="12" cy="12" r="9" />
            <path d="M12 11v5M12 8h.01" />
        </svg>
    );
}
