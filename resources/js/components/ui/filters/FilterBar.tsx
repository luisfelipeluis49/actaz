import { createContext, type ReactNode, useContext } from 'react';

import { Pop } from '../../motion/Pop';
import { buttonClasses } from '../Button';
import { cn } from '../cn';
import type { Filters } from './useFilters';

const FiltersContext = createContext<Filters | null>(null);

export function useFilterBar(): Filters {
    const filters = useContext(FiltersContext);
    if (!filters) throw new Error('Filter fields must be used inside <FilterBar>.');
    return filters;
}

function ClearButton({ onClear }: { onClear: () => void }) {
    return (
        <Pop>
            <button
                type="button"
                onClick={(event) => {
                    /* The button leaves with the filters, so the focus goes to the first field. */
                    event.currentTarget.form?.querySelector<HTMLElement>('input, select')?.focus();
                    onClear();
                }}
                aria-label="Limpar filtros"
                title="Limpar filtros"
                className={buttonClasses('ghost', 'md', 'w-10 !px-0 text-foreground-muted hover:text-foreground')}
            >
                <svg
                    aria-hidden="true"
                    viewBox="0 0 24 24"
                    className="size-4"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2"
                    strokeLinecap="round"
                >
                    <path d="M6 6l12 12M18 6 6 18" />
                </svg>
            </button>
        </Pop>
    );
}

export type FilterBarProps = {
    /** Names the group for assistive technology: "Filtrar processos". */
    label: string;
    filters: Filters;
    /** How many results there are: "12 processos". Announced when it changes. */
    summary?: ReactNode;
    /** At the far end: a `Segmented` for list or board. */
    end?: ReactNode;
    className?: string;
    children: ReactNode;
};

/**
 * Search and choices of a list, in one row of pills (approved Processos board). They apply as they
 * change, so there is no "Filtrar" button. Put `FilterSearch` first and the choices in `FilterGroup`s.
 */
export function FilterBar({ label, filters, summary, end, className, children }: FilterBarProps) {
    return (
        <form
            role="search"
            aria-label={label}
            onSubmit={(event) => {
                event.preventDefault();
                filters.apply();
            }}
            className={cn('flex flex-wrap items-center gap-2 print:hidden', className)}
        >
            <FiltersContext.Provider value={filters}>{children}</FiltersContext.Provider>
            {filters.active && <ClearButton onClear={filters.clear} />}
            {(summary || end) && (
                <div className="ml-auto flex items-center gap-4">
                    {summary && (
                        <p role="status" className="text-sm text-foreground-muted tabular-nums">
                            {summary}
                        </p>
                    )}
                    {end}
                </div>
            )}
        </form>
    );
}

/** Choices that belong together share one pill; a hairline separates them. */
export function FilterGroup({ children }: { children: ReactNode }) {
    return (
        <div className="ax-pill-clear flex min-h-10 max-w-full min-w-0 flex-wrap items-center overflow-clip rounded-[1.25rem]">
            {children}
        </div>
    );
}
