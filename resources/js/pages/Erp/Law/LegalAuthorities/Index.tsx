import { Head } from '@inertiajs/react';

import { AuthorityCard } from '../../../../components/law/authorities/AuthorityCard';
import { AuthorityFilters } from '../../../../components/law/authorities/AuthorityFilters';
import type {
    AuthorityFiltersState,
    AuthorityListItem,
    FilterOption,
} from '../../../../components/law/authorities/types';
import { EmptyState, Notice } from '../../../../components/deadlines/surface';
import { legalAuthoritiesText as text } from '../../../../i18n/legalAuthorities';
import ErpLayout from '../../../../layouts/ErpLayout';

interface LegalAuthoritiesIndexProps {
    firm_name: string;
    filters: AuthorityFiltersState;
    courts: string[];
    kinds: FilterOption[];
    validity_statuses: FilterOption[];
    authorities: AuthorityListItem[];
    total: number;
    sync_enabled: boolean;
}

function AuthorityResults({ authorities, total }: { authorities: AuthorityListItem[]; total: number }) {
    if (authorities.length === 0) {
        return (
            <EmptyState>
                <p className="font-medium text-foreground" data-authorities-empty>
                    {text.emptyTitle}
                </p>
                <p className="mt-1">{text.emptyBody}</p>
            </EmptyState>
        );
    }
    return (
        <section aria-labelledby="authority-results-title">
            <h2 id="authority-results-title" className="sr-only">
                {text.listCaption}
            </h2>
            <p role="status" className="mb-3 text-sm text-foreground-muted" data-authorities-total>
                {text.resultCount(total)}
            </p>
            <ul className="space-y-4">
                {authorities.map((authority) => (
                    <li key={authority.id}>
                        <AuthorityCard authority={authority} />
                    </li>
                ))}
            </ul>
        </section>
    );
}

export default function LegalAuthoritiesIndex(props: LegalAuthoritiesIndexProps) {
    return (
        <ErpLayout firmName={props.firm_name} title={text.pageTitle}>
            <Head title={text.headTitle} />
            <p className="mb-4 max-w-3xl text-sm text-foreground-muted" data-authorities-subtitle>
                {text.subtitle}
            </p>
            {!props.sync_enabled && (
                <Notice tone="neutral" role="note" className="mb-4">
                    {text.syncDisabled}
                </Notice>
            )}
            <AuthorityFilters
                filters={props.filters}
                courts={props.courts}
                kinds={props.kinds}
                validityStatuses={props.validity_statuses}
            />
            <AuthorityResults authorities={props.authorities} total={props.total} />
        </ErpLayout>
    );
}
