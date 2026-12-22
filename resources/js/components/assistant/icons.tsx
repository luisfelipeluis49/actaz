import { cn } from '../ui/cn';

/** 24 px grid, round caps, like the icons of the sidebar. */
const PATHS = {
    fold: 'm6 15 6-6 6 6',
    chevron: 'm6 9 6 6 6-6',
    send: 'M12 19V5M5.5 11.5 12 5l6.5 6.5',
    clip: 'm20 11.5-8.4 8.4a5 5 0 0 1-7.1-7.1l8.4-8.4a3.3 3.3 0 0 1 4.7 4.7l-8.4 8.4a1.7 1.7 0 0 1-2.4-2.4l7.8-7.7',
    mic: 'M12 15a3 3 0 0 0 3-3V6a3 3 0 0 0-6 0v6a3 3 0 0 0 3 3zM18.5 11.5a6.5 6.5 0 0 1-13 0M12 18v3',
    up: 'M12 18.5v-13M6.5 11 12 5.5l5.5 5.5',
    down: 'M12 5.5v13M6.5 13l5.5 5.5 5.5-5.5',
    close: 'm7 7 10 10M17 7 7 17',
    open: 'M7.5 16.5l9-9M9 7.5h7.5V15',
    more: 'M4 12h9M9 7l5 5-5 5',
} as const;

export type IconName = keyof typeof PATHS;

/** Decorative; the control around it carries the name. */
export function Icon({ name, className }: { name: IconName; className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={cn('size-4 shrink-0', className)}
            fill="none"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d={PATHS[name]} />
        </svg>
    );
}
