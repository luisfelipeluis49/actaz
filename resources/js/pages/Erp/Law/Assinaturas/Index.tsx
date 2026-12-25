import { Head, usePage } from '@inertiajs/react';

import { Notice } from '../../../../components/law/tools/Notice';
import { Lively } from '../../../../components/motion';
import {
    type EventRow,
    type RequestRow,
    SIGNATURES_PAGE as PAGE,
} from '../../../../components/law/tools/signature-types';
import { SignatureDetail } from '../../../../components/law/tools/SignatureDetail';
import { SignatureCreateForm } from '../../../../components/law/tools/SignatureForms';
import { Badge, Card, cn, EmptyState } from '../../../../components/ui';
import { signatureStatusLabel, signaturesPtBR as t } from '../../../../i18n/signatures';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    rows: RequestRow[];
    selected: number | null;
    events: EventRow[];
    documents: { id: number; title: string }[];
    filters: { request: number | null };
    can_manage: boolean;
    signing_enabled: boolean;
}

function PageNotices() {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    return (
        <>
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-4">
                    {status}
                </Notice>
            )}
            {errors && Object.keys(errors).length > 0 && (
                <Notice tone="danger" role="alert" className="mb-4">
                    {Object.values(errors).join(' ')}
                </Notice>
            )}
        </>
    );
}

function RequestItem({ row, selected }: { row: RequestRow; selected: boolean }) {
    return (
        <li>
            <a
                href={`${PAGE}?request=${row.id}`}
                className={cn('ax-focus-ring block px-4 py-3 hover:bg-surface-subtle', selected && 'bg-surface-subtle')}
                aria-current={selected ? 'true' : undefined}
            >
                <div className="flex items-center justify-between gap-3">
                    <span className="font-medium text-foreground">{row.document_title ?? t.detail.document}</span>
                    <Badge>{signatureStatusLabel(row.status)}</Badge>
                </div>
                <div className="mt-1 text-xs text-foreground-muted">
                    {row.signers.length} {row.signers.length === 1 ? 'signatário' : 'signatários'} · {row.created_at}
                </div>
            </a>
        </li>
    );
}

function RequestList({ rows, selected }: { rows: RequestRow[]; selected: number | null }) {
    return (
        <Card as="section" aria-labelledby="signature-list-title" className="overflow-hidden">
            <h2
                id="signature-list-title"
                className="border-b border-border px-4 py-3 text-base font-semibold text-foreground"
            >
                {t.listTitle}
            </h2>
            {rows.length === 0 ? (
                <EmptyState title={t.empty} className="rounded-none border-0 shadow-none">
                    {t.emptyHint}
                </EmptyState>
            ) : (
                <Lively as="ul" className="divide-y divide-border">
                    {rows.map((row) => (
                        <RequestItem key={row.id} row={row} selected={row.id === selected} />
                    ))}
                </Lively>
            )}
            <p className="border-t border-border px-4 py-2 text-xs text-foreground-muted">{t.hidden}</p>
        </Card>
    );
}

export default function AssinaturasIndex({
    firm,
    rows,
    selected,
    events,
    documents,
    can_manage,
    signing_enabled,
}: Props) {
    const detail = rows.find((row) => row.id === selected) ?? null;
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle} description={t.intro}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <PageNotices />
            {!signing_enabled && (
                <Notice tone="warning" className="mb-4">
                    {t.notConfigured}
                </Notice>
            )}
            {can_manage && signing_enabled && <SignatureCreateForm documents={documents} />}
            <div className="mt-6 grid gap-6 lg:grid-cols-2">
                <RequestList rows={rows} selected={selected} />
                <SignatureDetail detail={detail} events={events} />
            </div>
        </ErpLayout>
    );
}
