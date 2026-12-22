import type { ReactNode } from 'react';

import type { ItemKind } from './kinds';

/** Line icons of the agenda: decorative, the text beside them says the same. */
function LineIcon({ className = 'size-3.5', children }: { className?: string; children: ReactNode }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={className}
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            {children}
        </svg>
    );
}

const FLAG = <path d="M6 20.5V4.5h11.5l-2.5 4 2.5 4H6" />;
const CLIPBOARD = (
    <>
        <path d="M9 5H6.5A1.5 1.5 0 0 0 5 6.5v13A1.5 1.5 0 0 0 6.5 21h11a1.5 1.5 0 0 0 1.5-1.5v-13A1.5 1.5 0 0 0 17.5 5H15" />
        <path d="M9 3.5h6V7H9zM9 12h6M9 16h4" />
    </>
);

const DRAWINGS: Record<ItemKind, ReactNode> = {
    fatal: FLAG,
    soft: FLAG,
    hearing: (
        <path d="M12 4v16M8 20h8M5 7.5h14M5 7.5 2.5 13a2.7 2.7 0 0 0 5 0L5 7.5Zm14 0L16.5 13a2.7 2.7 0 0 0 5 0L19 7.5Z" />
    ),
    examination: CLIPBOARD,
    report_due: CLIPBOARD,
    appointment: (
        <>
            <rect x="4" y="5.5" width="16" height="15" rx="2.5" />
            <path d="M4 10.5h16M8.5 3.5v4M15.5 3.5v4" />
        </>
    ),
    task: (
        <>
            <circle cx="12" cy="12" r="8.5" />
            <path d="m8.5 12.3 2.4 2.4 4.6-4.9" />
        </>
    ),
};

export const KindIcon = ({ kind, className }: { kind: ItemKind; className?: string }) => (
    <LineIcon className={className}>{DRAWINGS[kind]}</LineIcon>
);

export const CheckIcon = ({ className }: { className?: string }) => (
    <LineIcon className={className}>
        <path d="m5 12.5 4.5 4.5L19 7.5" />
    </LineIcon>
);

export const ChevronIcon = ({ to, className = 'size-4' }: { to: 'left' | 'right'; className?: string }) => (
    <LineIcon className={className}>
        <path d={to === 'left' ? 'm14.5 6-6 6 6 6' : 'm9.5 6 6 6-6 6'} />
    </LineIcon>
);
