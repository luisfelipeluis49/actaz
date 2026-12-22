import { Head, Link } from '@inertiajs/react';

import { conversationName } from '../../../components/assistant';
import type { RunAuditView } from '../../../components/assistente/audit-types';
import { AuditRunCard } from '../../../components/assistente/AuditRunCard';
import { buttonClasses, Notice } from '../../../components/ui';
import { assistenteText as text } from '../../../i18n/assistente';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm_name: string;
    is_owner: boolean;
    session: {
        id: number;
        title: string | null;
        legal_case_id: number | null;
        user_id: number;
        created_at: string;
    };
    runs: RunAuditView[];
}

function LinkedCase({ id }: { id: number }) {
    return (
        <Link
            href={`/erp/juridico/cases/${id}`}
            className="ax-focus-ring rounded-sm font-medium text-foreground underline decoration-foreground/25 underline-offset-3 transition-colors duration-150 hover:decoration-foreground"
        >
            {text.linkedCase}
            {id}
        </Link>
    );
}

export default function AssistenteAudit({ firm_name, is_owner, session, runs }: Props) {
    const name = session.title ? conversationName(session.title) : `${text.sessionLabel}${session.id}`;
    return (
        <ErpLayout
            firmName={firm_name}
            title={text.auditPageTitle}
            description={
                <span className="ax-dotted-line">
                    <span>{name}</span>
                    {session.legal_case_id !== null && <LinkedCase id={session.legal_case_id} />}
                </span>
            }
            actions={
                is_owner && (
                    <Link href={`/erp/juridico/agentes/${session.id}`} className={buttonClasses('secondary')}>
                        {text.backToSession}
                    </Link>
                )
            }
        >
            <Head title={`${text.auditPageTitle} — ${name}`} />
            <div className="space-y-6">
                {!is_owner && (
                    <Notice tone="info" role="note">
                        {text.auditAccessNotice}
                    </Notice>
                )}
                {runs.map((run) => (
                    <AuditRunCard key={run.id} sessionId={session.id} run={run} />
                ))}
            </div>
        </ErpLayout>
    );
}
