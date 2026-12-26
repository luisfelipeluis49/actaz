import { Head } from '@inertiajs/react';

import { LeadLink, Notice, SectionCard } from '../../../../components/deadlines/surface';
import { AddWatchlistControl } from '../../../../components/publications/watchlist/AddWatchlistDialog';
import { HitsInbox } from '../../../../components/publications/watchlist/HitsInbox';
import type {
    CaseOption,
    ContactOption,
    StatusCount,
    WatchlistHit,
    WatchlistRow,
} from '../../../../components/publications/watchlist/types';
import { WatchlistTable } from '../../../../components/publications/watchlist/WatchlistTable';
import { watchlistText as text } from '../../../../i18n/publicationWatchlists';
import ErpLayout from '../../../../layouts/ErpLayout';
import FlashToast from '../../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    watchlists: WatchlistRow[];
    contacts: ContactOption[];
    hits: WatchlistHit[];
    cases: CaseOption[];
    filters: { status: string };
    counts: StatusCount[];
    watchlist_enabled: boolean;
    can_manage: boolean;
}

function DisabledNotice() {
    return (
        <Notice tone="warning" role="status" data-watchlist-disabled>
            <p className="font-medium">{text.disabled.title}</p>
            <p className="mt-1">{text.disabled.body}</p>
        </Notice>
    );
}

function WatchlistsSection({ watchlists, canManage }: { watchlists: WatchlistRow[]; canManage: boolean }) {
    return (
        <SectionCard id="watchlists-title" title={text.watchlists.title} description={text.watchlists.description}>
            <p className="mb-4 max-w-3xl text-sm text-foreground-muted">
                {canManage ? text.lgpd : text.watchlists.readOnly}
            </p>
            <WatchlistTable watchlists={watchlists} canManage={canManage} />
        </SectionCard>
    );
}

export default function PublicationWatchlist(props: Props) {
    const { firm, watchlists, contacts, hits, cases, filters, counts, watchlist_enabled, can_manage } = props;
    return (
        <ErpLayout
            firmName={firm.name}
            title={text.pageTitle}
            lead={<LeadLink href="/erp/juridico/publicacoes">‹ {text.back}</LeadLink>}
            description={text.intro}
            actions={can_manage && <AddWatchlistControl contacts={contacts} />}
        >
            <Head title={text.headTitle} />
            <div className="space-y-6">
                <FlashToast />
                {!watchlist_enabled && <DisabledNotice />}
                <p className="max-w-3xl text-sm text-foreground-muted" data-watchlist-retention>
                    {text.retention}
                </p>
                <WatchlistsSection watchlists={watchlists} canManage={can_manage} />
                <SectionCard id="watchlist-hits-title" title={text.hits.title} description={text.hits.description}>
                    <HitsInbox
                        hits={hits}
                        counts={counts}
                        status={filters.status}
                        contacts={contacts}
                        cases={cases}
                        canManage={can_manage}
                    />
                </SectionCard>
            </div>
        </ErpLayout>
    );
}
