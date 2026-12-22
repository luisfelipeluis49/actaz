import { Link } from '@inertiajs/react';

import { buttonClasses, cn } from '../../ui';

type PagerProps = {
    /** Names the group for assistive technology: "Páginas de despesas". */
    label: string;
    page: number;
    lastPage: number;
    /** Address of a page of the list, with everything else that is chosen. */
    href: (page: number) => string;
    /** "1 a 100 de 240". */
    summary: string;
    /** Parts of the page to read; everything when left out. */
    only?: string[];
};

function Step({ to, label, pager }: { to: number; label: string; pager: PagerProps }) {
    const look = buttonClasses('secondary', 'sm');
    if (to < 1 || to > pager.lastPage) {
        return (
            <span aria-disabled="true" className={cn(look, 'pointer-events-none opacity-50')}>
                {label}
            </span>
        );
    }
    return (
        <Link href={pager.href(to)} only={pager.only} preserveState className={look}>
            {label}
        </Link>
    );
}

/** The pages of a long list. A list that fits in one page has none. */
export function Pager(props: PagerProps) {
    if (props.lastPage <= 1) return null;
    return (
        <nav aria-label={props.label} className="flex items-center justify-end gap-2">
            <span className="mr-2 text-sm text-foreground-muted tabular-nums">{props.summary}</span>
            <Step to={props.page - 1} label="Anterior" pager={props} />
            <Step to={props.page + 1} label="Próxima" pager={props} />
        </nav>
    );
}
