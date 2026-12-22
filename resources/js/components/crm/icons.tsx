const PATHS = {
    checklist: 'M9 6h11M9 12h11M9 18h11M3.5 6l1 1 2-2M3.5 12l1 1 2-2M3.5 18l1 1 2-2',
    clock: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2',
    fold: 'M20 6v12M4 12h11m0 0-4-4m4 4-4 4',
    funnel: 'M3 4h18l-7 9v6l-4 2v-8z',
    up: 'm6 15 6-6 6 6',
    down: 'm6 9 6 6 6-6',
    remove: 'M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12M10 11v5M14 11v5',
    plus: 'M12 5v14M5 12h14',
    pen: 'M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4',
    ligacao:
        'M8.6 4H5.5A1.5 1.5 0 0 0 4 5.6 15.5 15.5 0 0 0 18.4 20a1.5 1.5 0 0 0 1.6-1.5v-3.1l-4.3-1.7-1.8 2.2a12 12 0 0 1-5.8-5.8l2.2-1.8z',
    email: 'M3.5 6h17v12h-17zM4 7l8 6 8-6',
    reuniao:
        'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM2.5 20a6.5 6.5 0 0 1 13 0M15.5 4.3a3.5 3.5 0 0 1 0 6.4M18 14.4a6.5 6.5 0 0 1 3.5 5.6',
    whatsapp: 'M20.5 11.7a8.5 8.5 0 0 1-12.6 7.4L3.5 20.5l1.4-4.3a8.5 8.5 0 1 1 15.6-4.5z',
    nota: 'M5 4h14v10.5L13.5 20H5zM13.5 20v-5.5H19M8.5 8.5h7M8.5 12h3.5',
    agendamento: 'M4.5 6h15v14h-15zM4.5 10.5h15M8.5 3.5V7M15.5 3.5V7',
    documentos: 'M6.5 3.5h7.5l3.5 3.5v13.5h-11zM13.5 3.5V7.5h4M9.5 12h5M9.5 15.5h5',
    lock: 'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3',
    chevron: 'm6 9 6 6 6-6',
    go: 'm9 6 6 6-6 6',
    form: 'M5 4h14v16H5zM8.5 8.5h7M8.5 12.5h7M8.5 16.5h3.5',
    chat: 'M4 5h16v11h-9l-4.5 4v-4H4zM8.5 10.5h.01M12 10.5h.01M15.5 10.5h.01',
    send: 'M4 12 20 4l-5 16-3.5-6.5zM11.5 13.5 20 4',
    tray: 'M4 13.5 6.5 5h11l2.5 8.5V19H4zM4 13.5h4.5l1.5 2.5h4l1.5-2.5H20',
    stop: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7.8v4.7M12 15.9v.1',
    warn: 'M12 9.2v4M12 16.5v.1M10.4 4 2.9 17.2A1.9 1.9 0 0 0 4.5 20h15a1.9 1.9 0 0 0 1.6-2.8L13.6 4a1.9 1.9 0 0 0-3.2 0Z',
    check: 'm5 12.5 4.5 4.5L19 7.5',
    percent:
        'M18.5 5.5l-13 13M7.5 10a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM16.5 19a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z',
    people: 'M12 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM5 20a7 7 0 0 1 14 0',
} as const;

export type CrmIconName = keyof typeof PATHS;

/** Decorative line icon; the text or the control around it says what it means. */
export function CrmIcon({ name, className = 'size-4' }: { name: CrmIconName; className?: string }) {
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
            <path d={PATHS[name]} />
        </svg>
    );
}
