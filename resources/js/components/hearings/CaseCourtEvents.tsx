import { usePage } from '@inertiajs/react';

import ExpertExaminationsSection from './ExpertExaminationsSection';
import HearingsSection from './HearingsSection';
import type { CourtEventsSection } from './types';

/**
 * Hearings and expert examinations on the case dossier (#30). Reads the `court_events` page prop itself, so
 * `Cases/Show.tsx` only needs one import and one render line.
 */
export default function CaseCourtEvents({ caseId }: { caseId: number }) {
    const section = usePage<{ court_events?: CourtEventsSection }>().props.court_events;
    if (!section) {
        return null;
    }

    return (
        <>
            <HearingsSection
                caseId={caseId}
                hearings={section.hearings}
                members={section.members}
                canManage={section.can_manage}
                hearingRules={section.hearing_rules}
                canCreateDeadlines={section.can_create_deadlines}
            />
            <ExpertExaminationsSection
                caseId={caseId}
                examinations={section.examinations}
                members={section.members}
                derivedRules={section.derived_rules}
                canManage={section.can_manage}
                canCreateDeadlines={section.can_create_deadlines}
            />
        </>
    );
}
