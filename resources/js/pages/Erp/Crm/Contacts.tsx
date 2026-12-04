import { Head, Link, router } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { CrmField, crmButton, crmField } from '../../../components/crm/Fields';
import Pagination, { type PaginatorLink } from '../../../components/erp/Pagination';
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

interface Props {
    firm: { name: string };
    contacts: { data: ContactRow[]; links: PaginatorLink[]; total: number };
    filters: { q: string | null; type: string | null; status: string | null; source: string | null };
    can_create: boolean;
}

const selects = [
    { name: 'type', label: crm.type, options: contactTypes },
    { name: 'status', label: crm.status, options: contactStatuses },
    { name: 'source', label: crm.source, options: contactSources },
] as const;

export default function Contacts({ firm, contacts, filters, can_create }: Props) {
    function applyFilters(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const entries = [...new FormData(event.currentTarget)].filter(([, value]) => value !== '');
        router.get('/erp/crm/contacts', Object.fromEntries(entries));
    }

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
                <form
                    onSubmit={applyFilters}
                    className="grid items-end gap-3 rounded-lg border border-slate-200 bg-white p-4 sm:grid-cols-2 xl:grid-cols-[2fr_1fr_1fr_1fr_auto]"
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
                {contacts.data.length === 0 ? (
                    <p className="rounded-lg border border-slate-200 bg-white p-4 text-sm text-slate-700">
                        {crm.noContacts}
                    </p>
                ) : (
                    <div
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200 bg-white focus-visible:outline-2"
                        role="region"
                        aria-label={crm.contacts}
                        tabIndex={0}
                    >
                        <table className="w-full text-left text-sm">
                            <caption className="sr-only">{crm.contacts}</caption>
                            <thead className="border-b border-slate-200 bg-slate-100">
                                <tr>
                                    {[crm.name, crm.type, crm.status, crm.source].map((heading) => (
                                        <th key={heading} scope="col" className="px-4 py-3">
                                            {heading}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-200">
                                {contacts.data.map((contact) => (
                                    <tr key={contact.id}>
                                        <th scope="row" className="px-4 py-3 font-medium">
                                            <Link
                                                className="underline underline-offset-2"
                                                href={`/erp/crm/contacts/${contact.id}`}
                                            >
                                                {contact.name}
                                            </Link>
                                            {contact.email && (
                                                <p className="font-normal text-slate-600 [overflow-wrap:anywhere]">
                                                    {contact.email}
                                                </p>
                                            )}
                                            {contact.phone && (
                                                <p className="font-normal text-slate-600">{contact.phone}</p>
                                            )}
                                        </th>
                                        <td className="px-4 py-3">
                                            {contactTypes[contact.contact_type] ?? contact.contact_type}
                                        </td>
                                        <td className="px-4 py-3">
                                            {contactStatuses[contact.status] ?? contact.status}
                                        </td>
                                        <td className="px-4 py-3">
                                            {contactSources[contact.source] ?? contact.source}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <Pagination links={contacts.links} />
            </div>
        </ErpLayout>
    );
}
