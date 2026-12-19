import { Head, Link } from '@inertiajs/react';

import type { RunAuditView } from '../../../components/assistente/audit-types';
import { AuditRunCard } from '../../../components/assistente/AuditRunCard';
import { Notice } from '../../../components/law/tools/Notice';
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

export default function AssistenteAudit({ firm_name, is_owner, session, runs }: Props) {
    const pageTitle = session.title
        ? `${text.auditPageTitle} — ${session.title}`
        : `${text.auditPageTitle} #${session.id}`;

    return (
        <ErpLayout firmName={firm_name} title={pageTitle}>
            <Head title={pageTitle} />
            <div className="max-w-5xl space-y-6">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <Link
                        href={is_owner ? `/erp/juridico/agentes/${session.id}` : '/erp/juridico/agentes'}
                        className="text-sm font-medium text-info-emphasis hover:underline"
                    >
                        ← {is_owner ? text.backToSession : text.backToList}
                    </Link>
                    {session.legal_case_id !== null && (
                        <Link
                            href={`/erp/juridico/cases/${session.legal_case_id}`}
                            className="text-sm font-medium text-foreground underline"
                        >
                            {text.linkedCase}
                            {session.legal_case_id}
                        </Link>
                    )}
                </div>
                {!is_owner && (
                    <Notice tone="info" role="note">
                        {text.auditAccessNotice}
                    </Notice>
                )}
                <div className="space-y-6">
                    {runs.map((run) => (
                        <AuditRunCard key={run.id} sessionId={session.id} run={run} />
                    ))}
                </div>
            </div>
        </ErpLayout>
    );
}
