import { Head } from '@inertiajs/react';
import { useMemo } from 'react';

import { NotConfigured, PageComposer, PageTasks, useOlder } from '../../../components/assistant';
import type { LinkedCase } from '../../../components/assistant/types';
import type { LegalWorkflowCatalogItem } from '../../../components/assistente/LegalWorkflowPicker';
import {
    type AuditSessionItem,
    AuditSessions,
    type PastSession,
    PastSessions,
} from '../../../components/assistente/SessionLists';
import { Card, cn } from '../../../components/ui';
import type { AiOff } from '../../../i18n/ai-off';
import { assistantText, assistenteText as text } from '../../../i18n/assistente';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm_name: string;
    ai_enabled: boolean;
    ai_off?: AiOff | null;
    sessions: PastSession[];
    cases: LinkedCase[];
    can_audit?: boolean;
    audit_sessions?: AuditSessionItem[];
    legal_workflows_enabled?: boolean;
    legal_workflows?: LegalWorkflowCatalogItem[];
}

type RecordsProps = { sessions: PastSession[]; cases: LinkedCase[]; audited: AuditSessionItem[] };

/** What is behind the cards: older conversations and, for auditors, everyone's. */
function Records({ sessions, cases, audited }: RecordsProps) {
    const older = useOlder(sessions);
    const caseLabels = useMemo(() => new Map(cases.map(({ id, label }) => [id, label])), [cases]);
    if (older === null || older.length + audited.length === 0) return null;
    const both = older.length > 0 && audited.length > 0;
    return (
        <div className={cn('grid items-start gap-6', both && 'xl:grid-cols-2')}>
            {older.length > 0 && <PastSessions sessions={older} caseLabels={caseLabels} />}
            {audited.length > 0 && <AuditSessions items={audited} />}
        </div>
    );
}

/** The assistant's own page (#394): ask with everything at hand, then every task and conversation. */
export default function Assistente({
    firm_name,
    ai_enabled,
    ai_off,
    sessions,
    cases,
    can_audit = false,
    audit_sessions = [],
    legal_workflows_enabled = false,
    legal_workflows = [],
}: Props) {
    return (
        <ErpLayout firmName={firm_name} title={text.title} description={assistantText.page.description}>
            <Head title={text.title} />
            <div className="space-y-8">
                {ai_enabled ? (
                    <PageComposer
                        cases={cases}
                        workflows={legal_workflows}
                        workflowsEnabled={legal_workflows_enabled}
                    />
                ) : (
                    <Card className="p-5">
                        <NotConfigured as="h2" off={ai_off} />
                    </Card>
                )}
                <PageTasks asking={ai_enabled} />
                <Records sessions={sessions} cases={cases} audited={can_audit ? audit_sessions : []} />
            </div>
        </ErpLayout>
    );
}
