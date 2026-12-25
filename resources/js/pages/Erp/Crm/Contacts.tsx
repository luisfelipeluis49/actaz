import { Head, Link } from '@inertiajs/react';

import { type ContactRow, ContactsTable } from '../../../components/crm/ContactsTable';
import { CrmIcon } from '../../../components/crm/icons';
import Pagination, { type PaginatorLink } from '../../../components/erp/Pagination';
import {
    buttonClasses,
    EmptyState,
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSearch,
    FilterSelect,
    SegmentedLinks,
    useFilters,
} from '../../../components/ui';
import { contactSources, contactStatuses, crm } from '../../../i18n/crm';
import { clientFormText } from '../../../i18n/crm-client';
import { contactListText as text } from '../../../i18n/crm-contact';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    contacts: { data: ContactRow[]; links: PaginatorLink[]; total: number };
    filters: { q: string | null; type: string | null; status: string | null; source: string | null };
    can_create: boolean;
}

const PATH = '/erp/crm/contacts';
const LISTS = [
    { type: null, label: text.everyone },
    { type: 'client', label: text.clients },
    { type: 'lead', label: text.leads },
];

const toOptions = (labels: Record<string, string>) =>
    Object.entries(labels).map(([value, label]) => ({ value, label }));

/** Another list keeps the search and the choices. */
function listHref(type: string | null, values: Filters['values']): string {
    const chosen = Object.entries({ type: type ?? '', ...values }).filter(([, value]) => value !== '');
    const query = new URLSearchParams(chosen).toString();
    return query ? `${PATH}?${query}` : PATH;
}

function Bar({ filters, type }: { filters: Filters; type: string | null }) {
    const lists = LISTS.map((list) => ({
        href: listHref(list.type, filters.values),
        label: list.label,
        current: list.type === type,
    }));
    return (
        <FilterBar
            label={text.filters}
            filters={filters}
            end={<SegmentedLinks label={text.lists} name="contact-lists" items={lists} />}
        >
            <FilterSearch name="q" label={text.search} placeholder={text.searchHint} />
            <FilterGroup>
                <FilterSelect name="status" label={crm.status} empty={crm.all} options={toOptions(contactStatuses)} />
                <FilterSelect name="source" label={crm.source} empty={crm.all} options={toOptions(contactSources)} />
            </FilterGroup>
        </FilterBar>
    );
}

function AddContact() {
    return (
        <div className="flex flex-wrap gap-2">
            <Link href="/erp/crm/clientes/novo" className={buttonClasses('secondary')}>
                {clientFormText.create}
            </Link>
            <Link href="/erp/crm/triagem" className={buttonClasses('primary')}>
                {crm.newLead}
            </Link>
        </div>
    );
}

export default function Contacts({ firm, contacts, filters, can_create }: Props) {
    const { q, type, status, source } = filters;
    const state = useFilters(PATH, { q, status, source }, { fixed: type ? { type } : {} });
    const total = text.total(contacts.total, type);
    const add = can_create && <AddContact />;
    const filtered = state.active || type !== null;
    return (
        <ErpLayout
            firmName={firm.name}
            title={crm.contacts}
            description={<p role="status">{state.active ? text.found(total) : `${total}.`}</p>}
            actions={add}
        >
            <Head title={crm.contacts} />
            <div className="space-y-4">
                <Bar filters={state} type={type} />
                {contacts.data.length === 0 ? (
                    <EmptyState
                        icon={<CrmIcon name="people" className="size-5" />}
                        title={filtered ? text.noMatch : text.none}
                        action={!filtered && add}
                    >
                        {filtered ? text.noMatchHint : text.noneHint}
                    </EmptyState>
                ) : (
                    <ContactsTable rows={contacts.data} />
                )}
                <Pagination links={contacts.links} />
            </div>
        </ErpLayout>
    );
}
