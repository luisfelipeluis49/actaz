import { Head, Link, router } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { CrmField, crmButton, crmField } from '../../../components/crm/Fields';
import Pagination, { type PaginatorLink } from '../../../components/erp/Pagination';
import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../../components/ui';
import { contactSources, contactStatuses, contactTypes, crm } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface ContactRow {
    id: number;
    name: string;
    email: string | null;
    phone: string | null;
    contact_type: string;
    status: string;
    source: string;
}

type Filters = { q: string | null; type: string | null; status: string | null; source: string | null };

interface Props {
    firm: { name: string };
    contacts: { data: ContactRow[]; links: PaginatorLink[]; total: number };
    filters: Filters;
    can_create: boolean;
}

const selects = [
    { name: 'type', label: crm.type, options: contactTypes },
    { name: 'status', label: crm.status, options: contactStatuses },
    { name: 'source', label: crm.source, options: contactSources },
] as const;

function applyFilters(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const entries = [...new FormData(event.currentTarget)].filter(([, value]) => value !== '');
    router.get('/erp/crm/contacts', Object.fromEntries(entries));
}

function ContactFilters({ filters }: { filters: Filters }) {
    return (
        <form
            onSubmit={applyFilters}
            className="grid items-end gap-3 rounded-card border border-border bg-surface p-4 shadow-elev-1 sm:grid-cols-2 xl:grid-cols-[2fr_1fr_1fr_1fr_auto]"
        >
            <CrmField id="q" label={crm.search}>
                <input
                    id="q"
                    name="q"
                    type="search"
                    maxLength={120}
                    defaultValue={filters.q ?? ''}
                    className={crmField}
                />
            </CrmField>
            {selects.map(({ name, label, options }) => (
                <CrmField id={name} label={label} key={name}>
                    <select id={name} name={name} defaultValue={filters[name] ?? ''} className={crmField}>
                        <option value="">{crm.all}</option>
                        {Object.entries(options).map(([key, value]) => (
                            <option key={key} value={key}>
                                {value}
                            </option>
                        ))}
                    </select>
                </CrmField>
            ))}
            <button type="submit" className={crmButton}>
                {crm.filter}
            </button>
        </form>
    );
}

function ContactTableRow({ contact }: { contact: ContactRow }) {
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                <Link
                    className="ax-focus-ring rounded-sm text-foreground underline underline-offset-2"
                    href={`/erp/crm/contacts/${contact.id}`}
                >
                    {contact.name}
                </Link>
                {contact.email && (
                    <p className="font-normal text-foreground-muted [overflow-wrap:anywhere]">{contact.email}</p>
                )}
                {contact.phone && <p className="font-normal text-foreground-muted">{contact.phone}</p>}
            </th>
            <TableCell>{contactTypes[contact.contact_type] ?? contact.contact_type}</TableCell>
            <TableCell>{contactStatuses[contact.status] ?? contact.status}</TableCell>
            <TableCell>{contactSources[contact.source] ?? contact.source}</TableCell>
        </TableRow>
    );
}

function ContactTable({ rows }: { rows: ContactRow[] }) {
    return (
        <Table caption={crm.contacts} captionHidden>
            <TableHead>
                <tr>
                    {[crm.name, crm.type, crm.status, crm.source].map((heading) => (
                        <TableHeaderCell key={heading}>{heading}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((contact) => (
                    <ContactTableRow key={contact.id} contact={contact} />
                ))}
            </TableBody>
        </Table>
    );
}

export default function Contacts({ firm, contacts, filters, can_create }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={crm.contacts}>
            <Head title={crm.contacts} />
            <div className="space-y-4">
                {can_create && (
                    <div className="flex justify-end">
                        <Link href="/erp/crm/triagem" className={crmButton}>
                            {crm.newLead}
                        </Link>
                    </div>
                )}
                <ContactFilters filters={filters} />
                {contacts.data.length === 0 ? (
                    <p className="rounded-card border border-border bg-surface p-4 text-sm text-foreground-muted">
                        {crm.noContacts}
                    </p>
                ) : (
                    <ContactTable rows={contacts.data} />
                )}
                <Pagination links={contacts.links} />
            </div>
        </ErpLayout>
    );
}
