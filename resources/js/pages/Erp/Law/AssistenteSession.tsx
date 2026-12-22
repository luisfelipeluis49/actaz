import { Head, Link } from '@inertiajs/react';

import { conversationName, FollowUp, SessionRuns, useSessionRuns } from '../../../components/assistant';
import type { AgentRun, AgentTypeOption, AskContext } from '../../../components/assistant/types';
import { buttonClasses } from '../../../components/ui';
import { assistantText, assistenteText as text } from '../../../i18n/assistente';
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
    runs: AgentRun[];
}

/** As much of its name as fits in two lines; the card below has the whole request. */
const TITLE_LIMIT = 64;

/** Every task of a conversation is about the same case or contact; its runs know their names. */
function aboutOf({ legal_case_id: id, is_sealed: sealed = false }: Props['session'], runs: AgentRun[]): AskContext {
    const known = runs.find((run) => run.case ?? run.contact);
    if (id === null) return { contact: known?.contact };
    return { case: known?.case ?? { id, label: `#${id}`, is_sealed: sealed } };
}

/** One conversation (#394): its tasks, newest first, and the next question about the same subject. */
export default function AssistenteSession({ firm_name, ai_enabled, session, runs: sent }: Props) {
    const runs = useSessionRuns(session.id, sent);
    const about = aboutOf(session, runs);
    return (
        <ErpLayout
            firmName={firm_name}
            title={conversationName(session.title, TITLE_LIMIT)}
            description={assistantText.session.hint}
            actions={
                <Link href={`/erp/juridico/agentes/${session.id}/auditoria`} className={buttonClasses('secondary')}>
                    {text.auditLink}
                </Link>
            }
        >
            <Head title={`${text.title} — ${conversationName(session.title)}`} />
            <div className="space-y-6">
                {ai_enabled && <FollowUp session={session.id} about={about} sealed={Boolean(session.is_sealed)} />}
                <SessionRuns runs={runs} />
            </div>
        </ErpLayout>
    );
}
