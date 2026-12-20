import { Head, Link } from '@inertiajs/react';

import type { LegalWorkflowCatalogItem } from '../../../components/assistente/LegalWorkflowPicker';
import { type CasePickerItem, NewSessionForm } from '../../../components/assistente/NewSessionForm';
import { Card } from '../../../components/ui';
import { assistenteText as text } from '../../../i18n/assistente';
import ErpLayout from '../../../layouts/ErpLayout';

interface SessionItem {
    id: number;
    title: string;
    legal_case_id: number | null;
    created_at: string;
    updated_at: string;
}

interface AuditSessionItem {
    id: number;
    user_id: number;
    legal_case_id: number | null;
    updated_at: string;
}

interface Props {
    firm_name: string;
    ai_enabled: boolean;
    sessions: SessionItem[];
    cases: CasePickerItem[];
    can_audit?: boolean;
    audit_sessions?: AuditSessionItem[];
    legal_workflows_enabled?: boolean;
    legal_workflows?: LegalWorkflowCatalogItem[];
}

const linkClass = 'ax-focus-ring rounded-control font-medium text-info-emphasis hover:underline';

function NotConfigured() {
    return (
        <section
            aria-labelledby="assistente-not-configured"
            className="rounded-card border border-warning/40 bg-warning-subtle p-5 text-warning-emphasis"
        >
            <h2 id="assistente-not-configured" className="text-base font-semibold">
                {text.notConfiguredTitle}
            </h2>
            <p className="mt-2 text-sm">{text.notConfiguredBody}</p>
            <Link href="/adm/site-identity" className="mt-3 inline-block text-sm font-semibold underline">
                {text.configureLink}
            </Link>
        </section>
    );
}

function SessionList({ sessions }: { sessions: SessionItem[] }) {
    return (
        <Card as="section" aria-labelledby="sessions-heading" className="p-5">
            <h2 id="sessions-heading" className="mb-3 text-base font-semibold text-foreground">
                {text.sessionsTitle}
            </h2>
            {sessions.length === 0 ? (
                <p className="text-sm text-foreground-muted">{text.noSessions}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {sessions.map((session) => (
                        <li key={session.id} className="flex items-center justify-between gap-4 py-3">
                            <div>
                                <Link href={`/erp/juridico/agentes/${session.id}`} className={linkClass}>
                                    {session.title}
                                </Link>
                                {session.legal_case_id !== null && (
                                    <p className="text-xs text-foreground-muted">
                                        {text.linkedCase}
                                        {session.legal_case_id}
                                    </p>
                                )}
                            </div>
                            <Link href={`/erp/juridico/agentes/${session.id}`} className={`text-sm ${linkClass}`}>
                                {text.openSession}
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </Card>
    );
}

function FirmAuditList({ items }: { items: AuditSessionItem[] }) {
    return (
        <Card as="section" aria-labelledby="audit-sessions-heading" className="p-5">
            <h2 id="audit-sessions-heading" className="mb-1 text-base font-semibold text-foreground">
                {text.firmAuditTitle}
            </h2>
            <p className="mb-3 text-xs text-foreground-muted">{text.firmAuditHint}</p>
            <ul className="divide-y divide-border">
                {items.map((item) => (
                    <li key={item.id} className="flex items-center justify-between gap-4 py-2.5 text-sm">
                        <span className="text-foreground">
                            {text.sessionLabel}
                            {item.id} · {text.userLabel}
                            {item.user_id}
                            {item.legal_case_id !== null && ` · ${text.linkedCase}${item.legal_case_id}`}
                        </span>
                        <Link href={`/erp/juridico/agentes/${item.id}/auditoria`} className={linkClass}>
                            {text.openAudit}
                        </Link>
                    </li>
                ))}
            </ul>
        </Card>
    );
}

export default function Assistente({
    firm_name,
    ai_enabled,
    sessions,
    cases,
    can_audit = false,
    audit_sessions = [],
    legal_workflows_enabled = false,
    legal_workflows = [],
}: Props) {
    return (
        <ErpLayout firmName={firm_name} title={text.title}>
            <Head title={text.title} />
            <div className="max-w-4xl space-y-6">
                <p className="text-sm text-foreground">{text.subtitle}</p>
                <p className="rounded-control border border-border bg-surface-subtle px-3 py-2 text-xs text-foreground">
                    {text.readOnlyNotice}
                </p>
                {ai_enabled ? (
                    <NewSessionForm
                        cases={cases}
                        workflowsEnabled={legal_workflows_enabled}
                        workflows={legal_workflows}
                    />
                ) : (
                    <NotConfigured />
                )}
                <SessionList sessions={sessions} />
                {can_audit && audit_sessions.length > 0 && <FirmAuditList items={audit_sessions} />}
            </div>
        </ErpLayout>
    );
}
