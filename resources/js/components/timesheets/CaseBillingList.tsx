import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { useLocalFilters } from '../finance/part-b/forms/useLocalFilters';
import { LedgerIcon } from '../finance/part-b/icons';
import { Lively } from '../motion';
import { Button, EmptyState, FilterBar, FilterSearch } from '../ui';
import { normalizeSearch } from '../ui/command-filter';
import type { CaseOption } from './hours';
import { billingAddress } from './rates';

/** Rows drawn at first and added with each "Mostrar mais". */
const PAGE = 50;

function Chevron() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-4 shrink-0 text-foreground-muted transition-transform group-hover:translate-x-0.5"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="m9 6 6 6-6 6" />
        </svg>
    );
}

function CaseLinks({ cases }: { cases: CaseOption[] }) {
    const [shown, setShown] = useState(PAGE);
    return (
        <>
            <Lively
                as="ul"
                className="divide-y divide-border overflow-hidden rounded-card border border-border bg-surface shadow-elev-1"
            >
                {cases.slice(0, shown).map(({ id, title }) => (
                    <li key={id}>
                        <Link
                            href={billingAddress(id)}
                            className="group ax-focus-ring flex min-h-12 items-center justify-between gap-4 px-4 py-2.5 text-sm font-medium transition-colors hover:bg-surface-subtle"
                        >
                            {title}
                            <Chevron />
                        </Link>
                    </li>
                ))}
            </Lively>
            {cases.length > shown && (
                <div className="text-center">
                    <Button variant="secondary" onClick={() => setShown(shown + PAGE)}>
                        Mostrar mais {Math.min(PAGE, cases.length - shown)}
                    </Button>
                </div>
            )}
        </>
    );
}

/** The cases, each one a way to how its hours are charged. */
export function CaseBillingList({ cases }: { cases: CaseOption[] }) {
    const filters = useLocalFilters({ q: '' });
    if (cases.length === 0) return <EmptyState icon={<LedgerIcon />} title="Nenhum processo ativo" />;
    const typed = normalizeSearch(filters.values.q);
    const found = cases.filter(({ title }) => normalizeSearch(title).includes(typed));
    const count = found.length === 1 ? '1 processo' : `${found.length} processos`;
    return (
        <div className="space-y-4">
            <FilterBar label="Buscar processo" filters={filters} summary={count}>
                <FilterSearch name="q" label="Buscar processo" placeholder="Buscar processo" />
            </FilterBar>
            {found.length > 0 ? (
                <CaseLinks cases={found} />
            ) : (
                <EmptyState icon={<LedgerIcon />} title="Nenhum processo com este nome" />
            )}
        </div>
    );
}
