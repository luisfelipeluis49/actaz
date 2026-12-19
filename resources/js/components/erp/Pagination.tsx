import { Link } from '@inertiajs/react';

import { cn } from '../ui';

export interface PaginatorLink {
    url: string | null;
    label: string;
    page?: number;
    active: boolean;
}

function label(link: PaginatorLink): string {
    if (link.label.includes('Previous')) {
        return '‹ Anterior';
    }
    if (link.label.includes('Next')) {
        return 'Próxima ›';
    }
    return link.label;
}

export default function Pagination({ links }: { links: PaginatorLink[] }) {
    if (links.length <= 3) {
        return null;
    }

    return (
        <nav aria-label="Paginação" className="flex flex-wrap items-center gap-1 text-sm">
            {links.map((link, index) =>
                link.url ? (
                    <Link
                        key={index}
                        href={link.url}
                        preserveScroll
                        aria-current={link.active ? 'page' : undefined}
                        className={cn(
                            'ax-focus-ring rounded-control px-3 py-1.5 tabular-nums',
                            link.active
                                ? 'bg-primary text-primary-foreground'
                                : 'border border-border-strong bg-surface text-foreground hover:bg-surface-subtle',
                        )}
                    >
                        {label(link)}
                    </Link>
                ) : (
                    <span key={index} className="px-2 py-1.5 text-foreground-muted opacity-70">
                        {label(link)}
                    </span>
                ),
            )}
        </nav>
    );
}
