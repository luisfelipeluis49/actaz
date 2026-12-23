import { Link } from '@inertiajs/react';

import { contactSources, contactStatuses, contactTypes, crm } from '../../i18n/crm';
import { contactListText as text } from '../../i18n/crm-contact';
import {
    Avatar,
    Badge,
    type BadgeTone,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../ui';

export interface ContactRow {
    id: number;
    name: string;
    email: string | null;
    phone: string | null;
    contact_type: string;
    status: string;
    source: string;
}

const STATUS_TONES: Record<string, BadgeTone> = {
    new: 'info',
    active: 'success',
    converted: 'success',
    inactive: 'neutral',
    lost: 'neutral',
};

/** The name's link covers the whole row, so any click on it opens the contact, in a new tab too. */
function NameCell({ contact }: { contact: ContactRow }) {
    const reach = [contact.email, contact.phone].filter(Boolean).join(' · ');
    return (
        <th scope="row" className="min-w-64 px-4 py-3 text-left font-normal">
            <span className="flex items-center gap-3">
                <Avatar name={contact.name} size="md" />
                <span className="min-w-0">
                    <Link
                        href={`/erp/crm/contacts/${contact.id}`}
                        className="ax-focus-ring rounded-sm font-medium [overflow-wrap:anywhere] text-foreground after:absolute after:inset-0 group-hover:underline"
                    >
                        {contact.name}
                    </Link>
                    <span className="mt-0.5 block text-xs [overflow-wrap:anywhere] text-foreground-muted">
                        {reach || text.noReach}
                    </span>
                </span>
            </span>
        </th>
    );
}

export function ContactsTable({ rows }: { rows: ContactRow[] }) {
    return (
        <Table caption={crm.contacts} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{text.contact}</TableHeaderCell>
                    <TableHeaderCell className="w-1/6">{crm.type}</TableHeaderCell>
                    <TableHeaderCell className="w-1/5">{crm.source}</TableHeaderCell>
                    <TableHeaderCell className="w-1/6">{crm.status}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((contact) => (
                    <TableRow key={contact.id} className="group relative">
                        <NameCell contact={contact} />
                        <TableCell className="text-foreground-muted">
                            {contactTypes[contact.contact_type] ?? contact.contact_type}
                        </TableCell>
                        <TableCell className="text-foreground-muted">
                            {contactSources[contact.source] ?? contact.source}
                        </TableCell>
                        <TableCell>
                            <Badge tone={STATUS_TONES[contact.status]}>
                                {contactStatuses[contact.status] ?? contact.status}
                            </Badge>
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}
