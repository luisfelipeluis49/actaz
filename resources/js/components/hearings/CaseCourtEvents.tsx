import { Link, usePage } from '@inertiajs/react';

import { linkClass } from '../deadlines/surface';
import { newDeadlinePath } from '../law/cases/CaseHeader';
import { Notice } from '../ui';
import ExpertExaminationsSection from './ExpertExaminationsSection';
import HearingsSection from './HearingsSection';
import type { CourtEventsSection } from './types';

/** The deadlines of a hearing or an examination follow the CPC, so here a person chooses the kind of count (#519). */
function CriminalNote({ caseId }: { caseId: number }) {
    return (
        <Notice tone="info" className="@3xl:col-span-2">
            Os prazos que saem de uma audiência ou perícia seguem a contagem do CPC, e este processo é da área penal.{' '}
            <Link href={newDeadlinePath(caseId)} className={linkClass}>
                Cadastre em “Novo prazo”
            </Link>{' '}
            e escolha o tipo.
        </Notice>
    );
}

/**
 * Hearings and expert examinations on the case dossier (#30). Reads the `court_events` page prop itself, so
 * `Cases/Show.tsx` only needs one import and one render line.
 */
export default function CaseCourtEvents({ caseId }: { caseId: number }) {
    const section = usePage<{ court_events?: CourtEventsSection }>().props.court_events;
    if (!section) {
        return null;
    }

    const canDerive = section.can_create_deadlines && !section.criminal;
    return (
        <>
            {section.criminal && section.can_create_deadlines && <CriminalNote caseId={caseId} />}
            <HearingsSection
                caseId={caseId}
                hearings={section.hearings}
                canManage={section.can_manage}
                hearingRules={section.hearing_rules}
                canCreateDeadlines={canDerive}
            />
            <ExpertExaminationsSection
                caseId={caseId}
                examinations={section.examinations}
                derivedRules={section.derived_rules}
                canManage={section.can_manage}
                canCreateDeadlines={canDerive}
            />
        </>
    );
}
