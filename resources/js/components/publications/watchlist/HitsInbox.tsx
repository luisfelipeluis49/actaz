import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { labelFor } from '../../../i18n/publications';
import { hitFilterLabels, watchlistBasePath, watchlistText } from '../../../i18n/publicationWatchlists';
import { cn } from '../../ui';
import { HitCard } from './HitCard';
import { LinkHitDialog } from './LinkHitDialog';
import type { CaseOption, ContactOption, StatusCount, WatchlistHit } from './types';

const text = watchlistText.hits;

function HitFilterPills({ counts, current }: { counts: StatusCount[]; current: string }) {
    return (
        <nav aria-label={text.filtersLabel} className="mb-4 flex flex-wrap gap-2">
            {counts.map(({ key, count }) => {
                const active = current === key;
                return (
                    <Link
                        key={key}
                        href={`${watchlistBasePath}?status=${key}`}
                        preserveScroll
                        aria-current={active ? 'page' : undefined}
                        data-hit-filter={key}
                        className={cn(
                            'ax-focus-ring rounded-pill border px-3 py-1 text-sm',
                            active
                                ? 'border-primary bg-primary text-primary-foreground'
                                : 'border-border-strong bg-surface text-foreground hover:bg-surface-subtle',
                        )}
                    >
                        {labelFor(hitFilterLabels, key)} <span aria-hidden="true">·</span> {count}
                    </Link>
                );
            })}
        </nav>
    );
}

interface HitsInboxProps {
    hits: WatchlistHit[];
    counts: StatusCount[];
    status: string;
    contacts: ContactOption[];
    cases: CaseOption[];
    canManage: boolean;
}

/** Review inbox: status filters, one card per match and the link dialog. */
export function HitsInbox({ hits, counts, status, contacts, cases, canManage }: HitsInboxProps) {
    const [linkingId, setLinkingId] = useState<number | null>(null);
    // Read the hit from the latest props so the dialog always posts the current revision.
    const linking = hits.find((hit) => hit.id === linkingId) ?? null;
    return (
        <>
            <HitFilterPills counts={counts} current={status} />
            {hits.length === 0 ? (
                <p className="rounded-card border border-border bg-surface px-4 py-6 text-center text-sm text-foreground-muted">
                    {text.empty}
                </p>
            ) : (
                <div className="space-y-4">
                    {hits.map((hit) => (
                        <HitCard key={hit.id} hit={hit} canManage={canManage} onLink={() => setLinkingId(hit.id)} />
                    ))}
                </div>
            )}
            {canManage && linking && (
                <LinkHitDialog hit={linking} contacts={contacts} cases={cases} onClose={() => setLinkingId(null)} />
            )}
        </>
    );
}
