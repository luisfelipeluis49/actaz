import { Head, Link, router, usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import { FollowUpForm } from '../../../components/assistente/FollowUpForm';
import { RunCard } from '../../../components/assistente/RunCard';
import type { AgentTypeOption, RunItem } from '../../../components/assistente/session-types';
import { Notice } from '../../../components/law/tools/Notice';
import { buttonClasses } from '../../../components/ui';
import { assistenteText as text } from '../../../i18n/assistente';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm_name: string;
    ai_enabled: boolean;
    agent_types: AgentTypeOption[];
    session: {
        id: number;
        title: string;
        legal_case_id: number | null;
        is_sealed?: boolean;
        created_at: string;
    };
    runs: RunItem[];
}

function usePollWhileActive(runs: RunItem[]) {
    const hasActiveRun = runs.some((r) => r.status === 'queued' || r.status === 'running');
    useEffect(() => {
        if (!hasActiveRun) {
            return;
        }
        const timer = window.setInterval(() => {
            router.reload({ only: ['runs'] });
        }, 2000);
        return () => window.clearInterval(timer);
    }, [hasActiveRun]);
}

function SessionNav({ session }: { session: Props['session'] }) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-2">
            <Link href="/erp/juridico/agentes" className="text-sm font-medium text-info-emphasis hover:underline">
                ← {text.backToList}
            </Link>
            <div className="flex items-center gap-4">
                {session.legal_case_id !== null && (
                    <Link
                        href={`/erp/juridico/cases/${session.legal_case_id}`}
                        className="text-sm font-medium text-foreground underline"
                    >
                        {text.linkedCase}
                        {session.legal_case_id}
                    </Link>
                )}
                <Link
                    href={`/erp/juridico/agentes/${session.id}/auditoria`}
                    className={buttonClasses('secondary', 'sm')}
                >
                    {text.auditLink}
                </Link>
            </div>
        </div>
    );
}

function SessionNotices() {
    const { status, errors } = usePage<{
        status?: string | null;
        errors?: Record<string, string>;
    }>().props;
    return (
        <>
            {status && (
                <Notice tone="success" role="status">
                    {status}
                </Notice>
            )}
            {errors?.plan && (
                <Notice tone="danger" role="alert">
                    {errors.plan}
                </Notice>
            )}
            {errors?.proposal && (
                <Notice tone="danger" role="alert">
                    {errors.proposal}
                </Notice>
            )}
        </>
    );
}

export default function AssistenteSession({ firm_name, ai_enabled, agent_types, session, runs }: Props) {
    usePollWhileActive(runs);
    return (
        <ErpLayout firmName={firm_name} title={session.title}>
            <Head title={`${text.title} — ${session.title}`} />
            <div className="max-w-4xl space-y-6">
                <SessionNav session={session} />
                <SessionNotices />
                {ai_enabled && <FollowUpForm sessionId={session.id} sealed={Boolean(session.is_sealed)} />}
                <div className="space-y-4">
                    {runs.map((run) => (
                        <RunCard key={run.id} sessionId={session.id} run={run} agentTypes={agent_types} />
                    ))}
                </div>
            </div>
        </ErpLayout>
    );
}
