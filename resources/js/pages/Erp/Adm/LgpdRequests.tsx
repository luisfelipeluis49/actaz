import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { checkClass, textLink } from '../../../components/adm/AdmUi';
import FormFromButton, { FormEnd } from '../../../components/law/cases/FormFromButton';
import {
    Badge,
    Button,
    EmptyState,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../components/ui';
import { formatDateBr, lgpdText } from '../../../i18n/lgpd';
import ErpLayout from '../../../layouts/ErpLayout';

interface RequestRow {
    id: number;
    contact_id: number | null;
    contact_name: string | null;
    request_type: string;
    channel: string;
    received_on: string;
    due_on: string;
    status: string;
    export_status: string | null;
    is_overdue: boolean;
    awaits_answer: boolean;
    simplified_replied_at: number | null;
    revision: number;
}

interface ContactOption {
    id: number;
    name: string;
    email: string | null;
    contact_type: string;
}

interface Props {
    firm: { id: number; name: string };
    requests: RequestRow[];
    contacts: ContactOption[];
    today: string;
}

const TYPE_OPTIONS = Object.entries(lgpdText.requestTypes).map(([value, label]) => ({ value, label }));
const CHANNEL_OPTIONS = Object.entries(lgpdText.channels).map(([value, label]) => ({ value, label }));

function useRequestForm(today: string, close: () => void) {
    const form = useForm({
        contact_id: '',
        request_type: 'acesso',
        channel: 'manual',
        received_on: today,
        simplified_immediate: false,
    });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post('/adm/lgpd', { preserveScroll: true, onSuccess: close });
    };
    return { form, submit };
}

type RequestForm = ReturnType<typeof useRequestForm>['form'];

function RequestFields({ form, contacts }: { form: RequestForm; contacts: ContactOption[] }) {
    const contactOptions = contacts.map((c) => ({
        value: String(c.id),
        label: `${c.name} ${c.email ? `(${c.email})` : ''}`,
    }));
    return (
        <>
            <FormField id="lgpd-contact" label="Titular (Contato)" required error={form.errors.contact_id}>
                <Select
                    value={form.data.contact_id}
                    onChange={(e) => form.setData('contact_id', e.target.value)}
                    placeholder="Selecione..."
                    options={contactOptions}
                />
            </FormField>
            <FormField id="lgpd-type" label="Tipo (Art. 18 LGPD)">
                <Select
                    value={form.data.request_type}
                    onChange={(e) => form.setData('request_type', e.target.value)}
                    options={TYPE_OPTIONS}
                />
            </FormField>
            <FormField id="lgpd-channel" label="Canal de recebimento">
                <Select
                    value={form.data.channel}
                    onChange={(e) => form.setData('channel', e.target.value)}
                    options={CHANNEL_OPTIONS}
                />
            </FormField>
            <FormField id="lgpd-received" label="Data do pedido">
                <Input
                    type="date"
                    value={form.data.received_on}
                    onChange={(e) => form.setData('received_on', e.target.value)}
                />
            </FormField>
        </>
    );
}

function RequestFormBody({ contacts, today, close }: { contacts: ContactOption[]; today: string; close: () => void }) {
    const { form, submit } = useRequestForm(today, close);
    return (
        <form onSubmit={submit} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
            <RequestFields form={form} contacts={contacts} />
            <label className="inline-flex items-center gap-2 text-sm text-foreground sm:col-span-2 lg:col-span-4">
                <input
                    type="checkbox"
                    className={checkClass}
                    checked={form.data.simplified_immediate}
                    onChange={(e) => form.setData('simplified_immediate', e.target.checked)}
                />
                Declaração simplificada imediata já entregue (art. 19, I)
            </label>
            <div className="sm:col-span-2 lg:col-span-4">
                <FormEnd onCancel={close}>
                    <Button type="submit" size="sm" loading={form.processing}>
                        Registrar solicitação
                    </Button>
                </FormEnd>
            </div>
        </form>
    );
}

function RequestTableRow({ req }: { req: RequestRow }) {
    return (
        <TableRow>
            <TableCell className="font-medium tabular-nums">#{req.id}</TableCell>
            <TableCell>{req.contact_name ?? 'Titular eliminado/anonimizado'}</TableCell>
            <TableCell>{lgpdText.requestTypes[req.request_type] ?? req.request_type}</TableCell>
            <TableCell className="text-foreground-muted">{lgpdText.channels[req.channel] ?? req.channel}</TableCell>
            <TableCell>
                <div className="flex flex-wrap items-center gap-2">
                    <span className="tabular-nums">{formatDateBr(req.due_on)}</span>
                    {req.is_overdue && <Badge tone="danger">{lgpdText.overdueBadge}</Badge>}
                </div>
            </TableCell>
            <TableCell>
                <div className="flex flex-wrap items-center gap-2">
                    <Badge>{lgpdText.statuses[req.status] ?? req.status}</Badge>
                    {req.awaits_answer && <Badge tone="warning">{lgpdText.answerMissing.badge}</Badge>}
                </div>
            </TableCell>
            <TableCell className="text-right">
                <Link href={`/adm/lgpd/${req.id}`} className={textLink}>
                    Abrir
                </Link>
            </TableCell>
        </TableRow>
    );
}

const COLUMNS = ['Protocolo', 'Titular', 'Tipo', 'Canal', 'Prazo legal (15 dias)', 'Status'];

function RequestsTable({ requests }: { requests: RequestRow[] }) {
    if (requests.length === 0) return <EmptyState title="Nenhuma solicitação LGPD registrada." />;
    return (
        <Table caption={lgpdText.pageTitle} captionHidden>
            <TableHead>
                <tr>
                    {COLUMNS.map((h) => (
                        <TableHeaderCell key={h}>{h}</TableHeaderCell>
                    ))}
                    <TableHeaderCell className="text-right">Ações</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {requests.map((req) => (
                    <RequestTableRow key={req.id} req={req} />
                ))}
            </TableBody>
        </Table>
    );
}

export default function LgpdRequests({ firm, requests, contacts, today }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={lgpdText.pageTitle} description={lgpdText.pageSubtitle}>
            <Head title={lgpdText.pageTitle} />
            <div className="space-y-6">
                <FormFromButton
                    button="Nova solicitação"
                    label="Registrar nova solicitação"
                    variant="primary"
                    form={(close) => <RequestFormBody contacts={contacts} today={today} close={close} />}
                />
                <RequestsTable requests={requests} />
            </div>
        </ErpLayout>
    );
}
