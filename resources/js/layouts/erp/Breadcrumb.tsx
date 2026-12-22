import { Link } from '@inertiajs/react';

import { Swap } from '../../components/motion';
import { cn } from '../../components/ui';
import type { Crumb } from './place';

function CrumbText({ crumb, last }: { crumb: Crumb; last: boolean }) {
    if (!crumb.href)
        return <span className={cn('truncate', last && 'font-medium text-foreground')}>{crumb.label}</span>;
    return (
        <Link
            href={crumb.href}
            prefetch="hover"
            className="ax-focus-ring truncate rounded-md font-medium text-foreground underline-offset-4 hover:underline"
        >
            {crumb.label}
        </Link>
    );
}

/** "Jurídico / Processos" in the top bar; on a detail page the last crumb links back to its list. */
export function Breadcrumb({ crumbs, className }: { crumbs: Crumb[]; className?: string }) {
    if (crumbs.length === 0) return <span className={className} />;
    return (
        <nav aria-label="Você está em" className={cn('min-w-0', className)}>
            <ol className="flex min-w-0 items-center gap-2 text-sm text-foreground-muted">
                {crumbs.map((crumb, index) => {
                    const last = index === crumbs.length - 1;
                    return (
                        <li key={index} className={cn('flex items-center gap-2', last ? 'min-w-0' : 'shrink-0')}>
                            {index > 0 && <span aria-hidden="true">/</span>}
                            <Swap value={crumb.label} className="min-w-0">
                                <CrumbText crumb={crumb} last={last} />
                            </Swap>
                        </li>
                    );
                })}
            </ol>
        </nav>
    );
}
