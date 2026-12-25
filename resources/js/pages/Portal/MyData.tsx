import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Badge, Button, buttonClasses, Card, CardTitle, FormField, Select } from '../../components/ui';
import { formatDateBr, lgpdText } from '../../i18n/lgpd';
import PortalLayout from '../../layouts/PortalLayout';

interface PortalRequestItem {
    id: number;
    request_type: string;
    received_on: string;
    due_on: string;
    status: string;
    response_text: string | null;
    response_sent_at: number | null;
    interim_text: string | null;
    export_status: string | null;
    export_expires_at: number | null;
    can_download_export: boolean;
}

interface Props {
    firm: { name: string };
    contact_name: string;
    contact_email: string | null;
    requests: PortalRequestItem[];
}

function NewRequestSection() {
    const form = useForm({
        request_type: 'acesso',
    });

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post('/portal/meus-dados', { preserveScroll: true });
    };

    return (
        <Card as="section" className="p-5">
            <CardTitle as="h2">{lgpdText.portal.newRequestTitle}</CardTitle>
            <form onSubmit={submit} className="mt-4 flex flex-wrap items-end gap-3">
                <FormField id="portal-lgpd-type" label="Tipo de solicitação" className="min-w-[260px] flex-1">
                    <Select
                        value={form.data.request_type}
                        onChange={(e) => form.setData('request_type', e.target.value)}
                        options={lgpdText.portalRequestTypes}
                    />
                </FormField>
                <Button type="submit" disabled={form.processing}>
                    {lgpdText.portal.submitLabel}
                </Button>
            </form>
        </Card>
    );
}

function RequestItem({ req }: { req: PortalRequestItem }) {
    return (
        <div className="space-y-2 rounded-card border border-border bg-surface p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-medium text-foreground">
                    #{req.id} — {lgpdText.requestTypes[req.request_type] ?? req.request_type}
                </span>
                <Badge>{lgpdText.statuses[req.status] ?? req.status}</Badge>
            </div>
            <p className="text-xs text-foreground-muted tabular-nums">
                Registrada em {formatDateBr(req.received_on)} · Prazo legal: {formatDateBr(req.due_on)}
            </p>
            {req.interim_text && (
                <div className="rounded-control bg-surface-subtle p-3 text-sm text-foreground">
                    <p className="font-medium">{lgpdText.portal.interim}</p>
                    <p className="mt-1 whitespace-pre-line">{req.interim_text}</p>
                </div>
            )}
            {req.response_text && (
                <div className="rounded-control bg-surface-subtle p-3 text-sm text-foreground">{req.response_text}</div>
            )}
            {req.can_download_export && (
                <div>
                    <a href={`/portal/meus-dados/${req.id}/download`} className={buttonClasses('primary', 'sm')}>
                        {lgpdText.portal.downloadExport}
                    </a>
                </div>
            )}
        </div>
    );
}

export default function MyData({ firm, contact_name, requests }: Props) {
    return (
        <PortalLayout title={lgpdText.portal.title} firmName={firm.name} authenticated contactName={contact_name}>
            <Head title={lgpdText.portal.title} />
            <div className="space-y-6">
                <div>
                    <h1 className="font-serif text-3xl leading-tight text-foreground">{lgpdText.portal.title}</h1>
                    <p className="mt-1 text-sm text-foreground-muted">{lgpdText.portal.subtitle}</p>
                </div>
                <NewRequestSection />
                <Card as="section" className="p-5">
                    <CardTitle as="h2">{lgpdText.portal.requestsTitle}</CardTitle>
                    {requests.length === 0 ? (
                        <p className="mt-3 text-sm text-foreground-muted">{lgpdText.portal.empty}</p>
                    ) : (
                        <div className="mt-4 space-y-4">
                            {requests.map((req) => (
                                <RequestItem key={req.id} req={req} />
                            ))}
                        </div>
                    )}
                </Card>
            </div>
        </PortalLayout>
    );
}
