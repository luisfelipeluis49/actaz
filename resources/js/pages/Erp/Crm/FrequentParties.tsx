import { Head, router } from '@inertiajs/react';
import { useState } from 'react';

import {
    Badge,
    Button,
    EmptyState,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    useConfirm,
} from '../../../components/ui';
import { formatIsoDateBR } from '../../../i18n/cases';
import { frequentText as text } from '../../../i18n/frequentParties';
import ErpLayout from '../../../layouts/ErpLayout';

type FrequentParty = {
    id: number;
    name: string;
    has_document: boolean;
    reason: string;
    marked_by: string;
    marked_on: string;
};

interface Props {
    firm: { name: string };
    parties: FrequentParty[];
}

const headings = [text.party, text.reason, text.markedBy, text.markedOn];

function Undo({ party }: { party: FrequentParty }) {
    const confirm = useConfirm();
    const [sending, setSending] = useState(false);
    const undo = async () => {
        const question = {
            title: text.undoTitle(party.name),
            description: text.undoDescription,
            confirmLabel: text.undo,
        };
        if (!(await confirm(question))) return;
        router.delete(`/erp/crm/partes-frequentes/${party.id}`, {
            preserveScroll: true,
            onStart: () => setSending(true),
            onFinish: () => setSending(false),
        });
    };
    return (
        <Button
            variant="secondary"
            size="sm"
            className="whitespace-nowrap"
            aria-label={text.undoLabel(party.name)}
            loading={sending}
            onClick={undo}
        >
            {text.undo}
        </Button>
    );
}

function PartyRow({ party }: { party: FrequentParty }) {
    return (
        <TableRow>
            <TableCell className="min-w-44 font-medium [overflow-wrap:anywhere]">
                {party.name}
                {party.has_document && (
                    <span className="mt-1 block">
                        <Badge>{text.cnpjSaved}</Badge>
                    </span>
                )}
                {/* On a phone the last column is off the screen, and this is the only action of the page. */}
                <span className="mt-2 block sm:hidden">
                    <Undo party={party} />
                </span>
            </TableCell>
            <TableCell className="min-w-56 [overflow-wrap:anywhere]">{party.reason || '—'}</TableCell>
            <TableCell>{party.marked_by}</TableCell>
            <TableCell className="tabular-nums">{formatIsoDateBR(party.marked_on)}</TableCell>
            <TableCell className="hidden sm:table-cell">
                <Undo party={party} />
            </TableCell>
        </TableRow>
    );
}

export default function FrequentParties({ firm, parties }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={text.title} description={text.description}>
            <Head title={text.title} />
            {parties.length === 0 ? (
                <EmptyState>{text.empty}</EmptyState>
            ) : (
                <Table caption={text.title} captionHidden>
                    <TableHead>
                        <tr>
                            {headings.map((heading) => (
                                <TableHeaderCell key={heading}>{heading}</TableHeaderCell>
                            ))}
                            <TableHeaderCell className="hidden sm:table-cell">{text.actions}</TableHeaderCell>
                        </tr>
                    </TableHead>
                    <TableBody>
                        {parties.map((party) => (
                            <PartyRow key={party.id} party={party} />
                        ))}
                    </TableBody>
                </Table>
            )}
        </ErpLayout>
    );
}
