const PATHS = {
    menu: 'M4 6h16M4 12h16M4 18h16',
    search: 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14Zm9 2-4.35-4.35',
    bell: 'M6 8a6 6 0 1 1 12 0c0 7 3 9 3 9H3s3-2 3-9Zm4.3 13a1.94 1.94 0 0 0 3.4 0',
} as const;

/** Decorative stroke icon for the shell; the button around it carries the accessible name. */
export function ShellIcon({ name, className = 'size-5' }: { name: keyof typeof PATHS; className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={className}
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
        >
            <path d={PATHS[name]} strokeLinecap="round" strokeLinejoin="round" />
        </svg>
    );
}
