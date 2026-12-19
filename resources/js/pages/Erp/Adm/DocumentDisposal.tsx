import { Head, router } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { checkClass, mutedText, PageFlash, SectionCard } from '../../../components/adm/AdmUi';
import { Button, FormField, Input } from '../../../components/ui';
import { formatTimestampBR } from '../../../i18n/cases';
import { vaultPtBR as t } from '../../../i18n/vault';
import ErpLayout from '../../../layouts/ErpLayout';

interface RetentionPolicyRow {
    document_kind: string;
    retention_years: number;
    legal_floor_years: number;
}

interface DueDocumentItem {
    id: number;
    title: string;
    kind: string;
    lifecycle_state: string;
    sha256: string;
    retention_ends_on: string;
    legal_hold: boolean;
    legal_case_id: number | null;
    blocked_reason: string | null;
    pending_request_id: number | null;
}

interface DisposalRequestView {
    id: number;
    status: string;
    reason: string;
    requested_by_name: string | null;
    decided_by_name: string | null;
    decision_note: string | null;
    decided_at: string | null;
    revision: number;
    can_decide: boolean;
    created_at: string;
    items: { document_id: number; sha256: string }[];
}

interface DisposalTermView {
    id: number;
    disposal_request_id: number;
    requested_by_name: string | null;
    approved_by_name: string | null;
    reason: string;
    items: { document_id: number; sha256: string; kind: string }[];
    disposed_at: string;
}

interface Props {
    firm: { id: number; name: string };
    due_documents: DueDocumentItem[];
    requests: DisposalRequestView[];
    terms: DisposalTermView[];
    policies: RetentionPolicyRow[];
}

function PolicyCard({ policy }: { policy: RetentionPolicyRow }) {
    const [years, setYears] = useState(policy.retention_years);
    const id = `policy-${policy.document_kind}`;
    const save = () =>
        router.post('/adm/eliminacao-documentos/politicas', {
            document_kind: policy.document_kind,
            retention_years: years,
        });
    return (
        <div className="rounded-control border border-border bg-surface p-3">
            <p className="text-sm font-medium text-foreground">
                {t.kindLabels[policy.document_kind] ?? policy.document_kind}
            </p>
            <p className="text-xs text-foreground-muted">{t.legalFloorLabel(policy.legal_floor_years)}</p>
            <div className="mt-2 flex items-center gap-2">
                <label htmlFor={id} className="sr-only">
                    {t.retentionYearsLabel}
                </label>
                <div className="w-20">
                    <Input
                        id={id}
                        type="number"
                        min={policy.legal_floor_years}
                        max={100}
                        value={years}
                        onChange={(e) => setYears(Number(e.target.value))}
                    />
                </div>
                <Button size="sm" onClick={save}>
                    {t.savePolicy}
                </Button>
            </div>
        </div>
    );
}

function PoliciesSection({ policies }: { policies: RetentionPolicyRow[] }) {
    return (
        <SectionCard title={t.retentionPoliciesTitle} className="mb-8">
            <div className="grid gap-3 md:grid-cols-3">
                {policies.map((policy) => (
                    <PolicyCard key={policy.document_kind} policy={policy} />
                ))}
            </div>
        </SectionCard>
    );
}

function DueItem({ doc, checked, onToggle }: { doc: DueDocumentItem; checked: boolean; onToggle: () => void }) {
    return (
        <li className="flex items-start gap-3 py-3">
            <input
                id={`due-${doc.id}`}
                type="checkbox"
                disabled={Boolean(doc.blocked_reason || doc.pending_request_id)}
                checked={checked}
                onChange={onToggle}
                className={`${checkClass} mt-1`}
            />
            <label htmlFor={`due-${doc.id}`} className="min-w-0 text-sm break-words">
                <span className="font-medium text-foreground">{doc.title}</span>
                <span className="block text-xs text-foreground-muted">
                    {t.kindLabels[doc.kind] ?? doc.kind} · {t.retentionEndsOn(doc.retention_ends_on)} · SHA-256:{' '}
                    {doc.sha256.slice(0, 12)}…
                </span>
                {doc.blocked_reason && (
                    <span className="block text-xs font-medium text-warning">{doc.blocked_reason}</span>
                )}
                {doc.pending_request_id && (
                    <span className="block text-xs font-medium text-info">
                        Solicitação #{doc.pending_request_id} pendente
                    </span>
                )}
            </label>
        </li>
    );
}

function useDueSelection() {
    const [selectedIds, setSelectedIds] = useState<number[]>([]);
    const [reason, setReason] = useState('');
    const toggle = (id: number) =>
        setSelectedIds((prev) => (prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id]));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        router.post('/adm/eliminacao-documentos/solicitar', { document_ids: selectedIds, reason });
    };
    return { selectedIds, reason, setReason, toggle, submit };
}

function DueQueueForm({ documents }: { documents: DueDocumentItem[] }) {
    const due = useDueSelection();
    return (
        <form onSubmit={due.submit} className="space-y-4">
            <ul className="divide-y divide-border">
                {documents.map((doc) => (
                    <DueItem
                        key={doc.id}
                        doc={doc}
                        checked={due.selectedIds.includes(doc.id)}
                        onToggle={() => due.toggle(doc.id)}
                    />
                ))}
            </ul>
            <FormField id="disposal-reason" label={t.disposalReasonLabel} required>
                <Input value={due.reason} onChange={(e) => due.setReason(e.target.value)} />
            </FormField>
            <Button type="submit" variant="danger" disabled={due.selectedIds.length === 0 || !due.reason.trim()}>
                {t.requestDisposal}
            </Button>
        </form>
    );
}

function decideRequest(req: DisposalRequestView, action: 'aprovar' | 'rejeitar') {
    router.post(`/adm/eliminacao-documentos/${req.id}/${action}`, { expected_revision: req.revision });
}

function RequestItem({ req }: { req: DisposalRequestView }) {
    return (
        <li className="flex flex-wrap items-center justify-between gap-4 py-3">
            <div>
                <p className="text-sm font-medium text-foreground">
                    Solicitação #{req.id} · {req.status} · {req.items.length} documento(s)
                </p>
                <p className="text-xs text-foreground-muted">
                    Solicitante: {req.requested_by_name ?? '—'} · Motivo: {req.reason}
                </p>
            </div>
            {req.can_decide && (
                <div className="flex items-center gap-2">
                    <Button variant="danger" size="sm" onClick={() => decideRequest(req, 'aprovar')}>
                        {t.approveDisposal}
                    </Button>
                    <Button variant="secondary" size="sm" onClick={() => decideRequest(req, 'rejeitar')}>
                        {t.rejectDisposal}
                    </Button>
                </div>
            )}
        </li>
    );
}

function TermItem({ term }: { term: DisposalTermView }) {
    const documents = Array.isArray(term.items)
        ? term.items.map((i) => `#${i.document_id} (${i.sha256.slice(0, 12)}…)`).join(', ')
        : '';
    return (
        <li className="py-3 text-sm">
            <p className="font-medium text-foreground">
                Termo #{term.id} · {formatTimestampBR(term.disposed_at)}
            </p>
            <p className="text-xs text-foreground-muted">
                Solicitante: {term.requested_by_name ?? '—'} · Aprovador: {term.approved_by_name ?? '—'} · Motivo:{' '}
                {term.reason}
            </p>
            <p className="mt-1 text-xs break-all text-foreground-muted">Documentos: {documents}</p>
        </li>
    );
}

function ListOrEmpty({ empty, children }: { empty: string | null; children: ReactNode }) {
    if (empty) return <p className={mutedText}>{empty}</p>;
    return <ul className="divide-y divide-border">{children}</ul>;
}

export default function DocumentDisposal({ firm, due_documents, requests, terms, policies }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={t.disposalPageTitle}>
            <Head title={`${t.disposalPageTitle} — ActaZ`} />
            <PageFlash errors="first" className="mb-5" />
            <p className="mb-6 max-w-3xl text-sm leading-6 text-foreground-muted">{t.disposalPageDescription}</p>
            <PoliciesSection policies={policies} />
            <SectionCard title={t.dueQueueTitle} className="mb-8">
                {due_documents.length === 0 ? (
                    <p className={mutedText}>{t.dueQueueEmpty}</p>
                ) : (
                    <DueQueueForm documents={due_documents} />
                )}
            </SectionCard>
            <SectionCard title={t.disposalRequestsTitle} className="mb-8">
                <ListOrEmpty empty={requests.length === 0 ? t.disposalRequestsEmpty : null}>
                    {requests.map((req) => (
                        <RequestItem key={req.id} req={req} />
                    ))}
                </ListOrEmpty>
            </SectionCard>
            <SectionCard title={t.disposalTermsTitle}>
                <ListOrEmpty empty={terms.length === 0 ? t.disposalTermsEmpty : null}>
                    {terms.map((term) => (
                        <TermItem key={term.id} term={term} />
                    ))}
                </ListOrEmpty>
            </SectionCard>
        </ErpLayout>
    );
}
