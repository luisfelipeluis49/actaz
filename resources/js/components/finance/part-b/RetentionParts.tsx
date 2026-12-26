import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { unreadableText } from '../../../i18n/unreadable';
import { Reveal } from '../../motion';
import {
    Button,
    Card,
    EmptyState,
    FormField,
    Input,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    Textarea,
} from '../../ui';

export type RetentionClient = {
    contact_id: number;
    client_name: string;
    last_billing_or_payment_on: string | null;
    contract_mandate_ended_on: string | null;
    retention_ends_on: string | null;
    tax_document_masked: string | null;
    /** The last digits of an old number that a person must check on the page of the client. */
    tax_document_to_review: string | null;
};

export const displayDate = (value: string | null) =>
    value ? new Intl.DateTimeFormat('pt-BR', { timeZone: 'UTC' }).format(new Date(`${value}T00:00:00Z`)) : '—';

type SettingsProps = {
    open: boolean;
    setOpen: (open: boolean) => void;
    canManage: boolean;
    note: string | null;
    noteUnreadable: boolean;
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

export function RetentionSettings({ open, setOpen, canManage, note, noteUnreadable, onSubmit }: SettingsProps) {
    return (
        <Card>
            <form onSubmit={onSubmit} className="space-y-4 p-5">
                <label className="flex min-h-10 items-center gap-3 font-medium text-foreground">
                    <input
                        type="checkbox"
                        className="ax-focus-ring size-4 accent-primary"
                        checked={open}
                        disabled={!canManage}
                        onChange={(event) => setOpen(event.target.checked)}
                    />
                    Processo fiscal em aberto
                </label>
                {open && (
                    <Reveal>
                        <FormField
                            label="Nota sobre o processo fiscal"
                            id="retention-note"
                            hint={noteUnreadable ? unreadableText.note : undefined}
                        >
                            <Textarea
                                name="tax_proceeding_note"
                                required={!noteUnreadable}
                                maxLength={240}
                                disabled={!canManage}
                                defaultValue={note ?? ''}
                                className="min-h-24"
                            />
                        </FormField>
                    </Reveal>
                )}
                {canManage && <Button type="submit">Salvar configuração</Button>}
            </form>
        </Card>
    );
}

/** Another number drops the address and the tax answers, which belong to the old one, so the field says it before. */
function documentHint({ tax_document_masked: stored, tax_document_to_review: old }: RetentionClient) {
    if (!stored && old) {
        return `Há um número antigo, ${old}, que está errado ou incompleto. Digite o correto. O número é criptografado.`;
    }
    if (!stored) return 'Nenhum documento informado. O número é criptografado.';
    return `Documento atual: ${stored}. Outro número apaga o endereço e as respostas para a NFS-e, que são do atual.`;
}

/** Errors stay at the field of the client they belong to; what was typed stays too. */
function ClientForm({ client }: { client: RetentionClient }) {
    const form = useForm({ contract_mandate_ended_on: client.contract_mandate_ended_on ?? '', tax_document: '' });
    const submit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        form.post(`/erp/financeiro/retencao/clientes/${client.contact_id}`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => form.setData('tax_document', ''),
        });
    };
    return (
        <form onSubmit={submit} className="grid min-w-56 gap-2">
            <FormField label="Data de encerramento" error={form.errors.contract_mandate_ended_on}>
                <Input
                    type="date"
                    name="contract_mandate_ended_on"
                    value={form.data.contract_mandate_ended_on}
                    onChange={(event) => form.setData('contract_mandate_ended_on', event.target.value)}
                />
            </FormField>
            <FormField
                label="CPF ou CNPJ"
                hint={documentHint(client)}
                error={form.errors.tax_document}
                id={`retention-document-input-${client.contact_id}`}
            >
                <Input
                    name="tax_document"
                    maxLength={30}
                    autoComplete="off"
                    value={form.data.tax_document}
                    onChange={(event) => form.setData('tax_document', event.target.value)}
                />
            </FormField>
            <Button type="submit" size="sm" loading={form.processing}>
                Salvar dados
            </Button>
        </form>
    );
}

function ClientRow({ client, canManage }: { client: RetentionClient; canManage: boolean }) {
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                {client.client_name}
            </th>
            <TableCell className="tabular-nums">{displayDate(client.last_billing_or_payment_on)}</TableCell>
            <TableCell>
                {client.tax_document_masked ?? (client.tax_document_to_review ? null : 'Não informado')}
                {client.tax_document_to_review && (
                    <p className="text-xs text-foreground-muted">{client.tax_document_to_review}, a conferir</p>
                )}
            </TableCell>
            <TableCell>
                {canManage ? <ClientForm client={client} /> : (client.contract_mandate_ended_on ?? '—')}
            </TableCell>
            <TableCell className="tabular-nums">
                {client.retention_ends_on ? displayDate(client.retention_ends_on) : 'Sem data-base'}
            </TableCell>
        </TableRow>
    );
}

export function RetentionTable({ clients, canManage }: { clients: RetentionClient[]; canManage: boolean }) {
    if (clients.length === 0) return <EmptyState title="Nenhum cliente com prazo informativo" />;
    return (
        <Table
            caption="Nenhum dado é eliminado automaticamente. Os prazos são calculados pela última cobrança ou pagamento e pelo encerramento registrado."
            className="min-w-[700px] [&>caption]:font-sans [&>caption]:text-sm"
        >
            <TableHead>
                <tr>
                    <TableHeaderCell>Cliente</TableHeaderCell>
                    <TableHeaderCell>Última cobrança/pagamento</TableHeaderCell>
                    <TableHeaderCell>Documento fiscal</TableHeaderCell>
                    <TableHeaderCell>Fim do contrato/mandato</TableHeaderCell>
                    <TableHeaderCell>Retenção até</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {clients.map((client) => (
                    <ClientRow key={client.contact_id} client={client} canManage={canManage} />
                ))}
            </TableBody>
        </Table>
    );
}
