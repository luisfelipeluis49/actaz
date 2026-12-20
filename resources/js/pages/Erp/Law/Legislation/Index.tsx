import { Head } from '@inertiajs/react';

import { EmptyState, Notice } from '../../../../components/deadlines/surface';
import { LegislationFilters } from '../../../../components/law/legislation/LegislationFilters';
import { NormCard } from '../../../../components/law/legislation/NormCard';
import type { FilterOption, LegislationFiltersState, NormListItem } from '../../../../components/law/legislation/types';
import { legislationText as text } from '../../../../i18n/legislation';
import ErpLayout from '../../../../layouts/ErpLayout';

interface LegislationIndexProps {
    firm_name: string;
    filters: LegislationFiltersState;
    norm_types: FilterOption[];
    validity_statuses: FilterOption[];
    norms: NormListItem[];
    total: number;
    sync_enabled: boolean;
}

function NormResults({ norms, total }: { norms: NormListItem[]; total: number }) {
    if (norms.length === 0) {
        return (
            <EmptyState>
                <p className="font-medium text-foreground" data-norms-empty>
                    {text.emptyTitle}
                </p>
                <p className="mt-1">{text.emptyBody}</p>
            </EmptyState>
        );
    }
    return (
        <section aria-labelledby="norm-results-title">
            <h2 id="norm-results-title" className="sr-only">
                {text.listCaption}
            </h2>
            <p role="status" className="mb-3 text-sm text-foreground-muted" data-norms-total>
                {text.resultCount(total)}
            </p>
            <ul className="space-y-4">
                {norms.map((norm) => (
                    <li key={norm.id}>
                        <NormCard norm={norm} />
                    </li>
                ))}
            </ul>
        </section>
    );
}

export default function LegislationIndex(props: LegislationIndexProps) {
    return (
        <ErpLayout firmName={props.firm_name} title={text.pageTitle}>
            <Head title={text.headTitle} />
            <p className="mb-4 max-w-3xl text-sm text-foreground-muted" data-legislation-subtitle>
                {text.subtitle}
            </p>
            {!props.sync_enabled && (
                <Notice tone="neutral" role="note" className="mb-4" data-sync-disabled>
                    {text.syncDisabled}
                </Notice>
            )}
            <LegislationFilters
                filters={props.filters}
                normTypes={props.norm_types}
                validityStatuses={props.validity_statuses}
            />
            <NormResults norms={props.norms} total={props.total} />
        </ErpLayout>
    );
}
