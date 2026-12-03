import { Link } from '@inertiajs/react';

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
                        className={`rounded-md px-3 py-1.5 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 ${
                            link.active
                                ? 'bg-slate-900 text-white'
                                : 'border border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
                        }`}
                    >
                        {label(link)}
                    </Link>
                ) : (
                    <span key={index} className="px-2 py-1.5 text-slate-400">
                        {label(link)}
                    </span>
                ),
            )}
        </nav>
    );
}
