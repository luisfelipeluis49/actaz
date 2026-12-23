import { caseBillingText as text } from '../../../../i18n/caseBilling';
import { SmoothHeight } from '../../../motion';
import { FilterBar, FilterGroup, type Filters, FilterSearch, FilterSelect, FilterToggle, Stat } from '../../../ui';
import { Figure, longest } from '../Figure';
import { money } from '../money';
import { BILLING_URL, hoursOf, receivablesHref, toBillCents } from './figures';
import type { BillingFilters, BillingPage } from './types';

type Tile = { label: string; cents: string; hint: string; href?: string };

/** The page with the current filters, narrowed to what there is to bill. */
function pendingHref({ client_id: client, q }: BillingFilters): string {
    const query = new URLSearchParams({ pending: 'true' });
    if (client !== null) query.set('client_id', String(client));
    if (q) query.set('q', q);
    return `${BILLING_URL}?${query}`;
}

function tilesOf({ listing: { totals }, filters, can_manage: canManage }: BillingPage): Tile[] {
    // The titles page knows none of these filters' effects, so only the unfiltered total links there.
    const narrowed = filters.client_id !== null || filters.pending !== null || filters.q !== '';
    const toBill: Tile = {
        label: text.toBill,
        cents: toBillCents(totals),
        hint: text.toBillHint(hoursOf(totals.minutes ?? 0), money(totals.expense_cents ?? '0')),
        href: pendingHref(filters),
    };
    const billed: Tile[] = [
        { label: text.invoiced, cents: totals.invoiced_cents, hint: text.invoicedHint },
        { label: text.received, cents: totals.received_cents, hint: text.receivedHint },
        {
            label: text.open,
            cents: totals.open_cents,
            hint: text.openHint,
            href: narrowed ? undefined : receivablesHref(null),
        },
    ];
    return canManage ? [toBill, ...billed] : billed;
}

/** What waits for an invoice first, then what was billed and what came in. */
export function BillingTiles(page: BillingPage) {
    const tiles = tilesOf(page);
    const room = longest(tiles.map(({ cents }) => money(cents)));
    const columns = page.can_manage ? 'xl:grid-cols-4' : 'xl:grid-cols-3';
    return (
        <section aria-label={text.totalsLabel} className={`grid gap-4 sm:grid-cols-2 ${columns}`}>
            {tiles.map(({ label, cents, hint, href }) => (
                <Stat
                    key={label}
                    className="@container"
                    label={label}
                    value={<Figure room={room}>{money(cents)}</Figure>}
                    hint={hint}
                    href={href}
                />
            ))}
        </section>
    );
}

/** How many are listed; restricted ones have a line of their own and are not in that number. */
function summaryOf({ listing: { case_count: count, restricted } }: BillingPage): string {
    return restricted ? text.casesAndRestricted(count, restricted.count) : text.cases(count);
}

export function BillingFilterBar({ page, filters }: { page: BillingPage; filters: Filters }) {
    const clients = page.listing.clients.map(({ id, name }) => ({ value: String(id), label: name }));
    return (
        <SmoothHeight className="[overflow-clip-margin:1.5rem]">
            <FilterBar label={text.filters} filters={filters} summary={summaryOf(page)}>
                <FilterSearch name="q" label={text.search} placeholder={text.search} />
                <FilterGroup>
                    <FilterSelect name="client_id" label={text.client} empty={text.anyClient} options={clients} />
                </FilterGroup>
                {page.can_manage && <FilterToggle name="pending" label={text.onlyPending} />}
            </FilterBar>
        </SmoothHeight>
    );
}
