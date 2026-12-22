import type { ReactNode } from 'react';

/** Line icons of the case screens (24 box, round caps). Decorative: the control around them has the name. */
function Icon({ className = 'size-4', children }: { className?: string; children: ReactNode }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={className}
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            {children}
        </svg>
    );
}

type IconProps = { className?: string };

/** A list with a panel open at its side. */
export const SidePanelIcon = (props: IconProps) => (
    <Icon {...props}>
        <rect x="3.5" y="4.5" width="17" height="15" rx="3" />
        <path d="M14 4.5v15M17 9h.5M17 12.5h.5" />
    </Icon>
);

export const CaseIcon = (props: IconProps) => (
    <Icon {...props}>
        <rect x="3.5" y="7.5" width="17" height="12" rx="2.5" />
        <path d="M9 7.5V6a1.5 1.5 0 0 1 1.5-1.5h3A1.5 1.5 0 0 1 15 6v1.5M3.5 12.5h17M12 11.5v2" />
    </Icon>
);

export const SearchIcon = (props: IconProps) => (
    <Icon {...props}>
        <circle cx="11" cy="11" r="6.5" />
        <path d="m20 20-4.2-4.2" />
    </Icon>
);

export const CopyIcon = (props: IconProps) => (
    <Icon {...props}>
        <rect x="8.5" y="8.5" width="11" height="11" rx="2.5" />
        <path d="M15.5 8.5V7A2.5 2.5 0 0 0 13 4.5H7A2.5 2.5 0 0 0 4.5 7v6A2.5 2.5 0 0 0 7 15.5h1.5" />
    </Icon>
);

export const CheckIcon = (props: IconProps) => (
    <Icon {...props}>
        <path d="m5 12.5 4.5 4.5L19 7.5" />
    </Icon>
);

export const ChevronDownIcon = (props: IconProps) => (
    <Icon {...props}>
        <path d="m6 9.5 6 6 6-6" />
    </Icon>
);
