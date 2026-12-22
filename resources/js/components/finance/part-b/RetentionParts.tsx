import type { FormEvent } from 'react';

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
};

type ClientSubmit = (event: FormEvent<HTMLFormElement>, contactId: number) => void;

export const displayDate = (value: string | null) =>
    value ? new Intl.DateTimeFormat('pt-BR', { timeZone: 'UTC' }).format(new Date(`${value}T00:00:00Z`)) : '—';

type SettingsProps = {
    open: boolean;
    setOpen: (open: boolean) => void;
    canManage: boolean;
    note: string | null;
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

export function RetentionSettings({ open, setOpen, canManage, note, onSubmit }: SettingsProps) {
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
                        <FormField label="Nota sobre o processo fiscal" id="retention-note">
                            <Textarea
                                name="tax_proceeding_note"
                                required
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

function ClientForm({ client, onSubmit }: { client: RetentionClient; onSubmit: ClientSubmit }) {
    return (
        <form onSubmit={(event) => onSubmit(event, client.contact_id)} className="grid min-w-56 gap-2">
            <FormField label="Data de encerramento">
                <Input
                    type="date"
                    name="contract_mandate_ended_on"
                    defaultValue={client.contract_mandate_ended_on ?? ''}
                />
            </FormField>
            <FormField
                label="CPF ou CNPJ (somente dígitos)"
                hint={`Documento atual: ${client.tax_document_masked ?? 'não informado'}. O novo documento é criptografado.`}
                id={`retention-document-input-${client.contact_id}`}
            >
                <Input type="text" name="tax_document" inputMode="numeric" maxLength={14} autoComplete="off" />
            </FormField>
            <Button type="submit" size="sm">
                Salvar dados
            </Button>
        </form>
    );
}

function ClientRow({
    client,
    canManage,
    onSubmit,
}: {
    client: RetentionClient;
    canManage: boolean;
    onSubmit: ClientSubmit;
}) {
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                {client.client_name}
            </th>
            <TableCell className="tabular-nums">{displayDate(client.last_billing_or_payment_on)}</TableCell>
            <TableCell>{client.tax_document_masked ?? 'Não informado'}</TableCell>
            <TableCell>
                {canManage ? (
                    <ClientForm client={client} onSubmit={onSubmit} />
                ) : (
                    (client.contract_mandate_ended_on ?? '—')
                )}
            </TableCell>
            <TableCell className="tabular-nums">
                {client.retention_ends_on ? displayDate(client.retention_ends_on) : 'Sem data-base'}
            </TableCell>
        </TableRow>
    );
}

export function RetentionTable({
    clients,
    canManage,
    onSubmit,
}: {
    clients: RetentionClient[];
    canManage: boolean;
    onSubmit: ClientSubmit;
}) {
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
                    <ClientRow key={client.contact_id} client={client} canManage={canManage} onSubmit={onSubmit} />
                ))}
            </TableBody>
        </Table>
    );
}
