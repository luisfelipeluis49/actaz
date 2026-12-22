import { Head } from '@inertiajs/react';
import { useState } from 'react';

import { AskAssistant } from '@/components/assistant/AskAssistant';
import { Button } from '@/components/ui';

import { formatPlainDate } from '../../../../components/agenda/dates';
import AgendaFilters, { type AgendaFilterValues } from '../../../../components/hearings/AgendaFilters';
import { ExaminationsTable, HearingsTable } from '../../../../components/hearings/AgendaTables';
import ExaminationDialog from '../../../../components/hearings/ExaminationDialog';
import HearingDialog from '../../../../components/hearings/HearingDialog';
import type { CaseOption, ExaminationView, HearingView, MemberOption } from '../../../../components/hearings/types';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import { hearingStrings as t } from '../../../../i18n/hearings';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    filters: AgendaFilterValues;
    period: { start: string; end: string };
    today: string;
    hearings: HearingView[];
    examinations: ExaminationView[];
    cases: CaseOption[];
    members: MemberOption[];
    permissions: { can_manage: boolean; can_create_deadlines: boolean };
}

/** General wording only: the prompt never carries case data. */
const PREPARE_PROMPT =
    'Revise a agenda de audiências e perícias das próximas semanas: aponte conflitos de horário e o que preparar.';

function HeaderActions({
    canManage,
    onHearing,
    onExamination,
}: {
    canManage: boolean;
    onHearing: () => void;
    onExamination: () => void;
}) {
    return (
        <>
            <AskAssistant prompt={PREPARE_PROMPT} context={null} size="md">
                Preparar a agenda
            </AskAssistant>
            {canManage && (
                <>
                    <Button variant="secondary" onClick={onExamination}>
                        {t.newExamination}
                    </Button>
                    <Button onClick={onHearing}>{t.newHearing}</Button>
                </>
            )}
        </>
    );
}

interface ListingsProps extends Pick<Props, 'hearings' | 'examinations'> {
    kind: string | null;
    onHearing?: (hearing: HearingView) => void;
    onExamination?: (examination: ExaminationView) => void;
}

function Listings({ kind, hearings, examinations, onHearing, onExamination }: ListingsProps) {
    return (
        <>
            {kind !== 'expert_examination' && <HearingsTable hearings={hearings} onEdit={onHearing} />}
            {kind !== 'hearing' && <ExaminationsTable examinations={examinations} onEdit={onExamination} />}
        </>
    );
}

interface DialogsProps extends Pick<Props, 'cases' | 'members'> {
    hearing: HearingView | 'new' | null;
    examination: ExaminationView | 'new' | null;
    closeHearing: () => void;
    closeExamination: () => void;
}

function AgendaDialogs({ hearing, examination, cases, members, closeHearing, closeExamination }: DialogsProps) {
    return (
        <>
            {hearing !== null && (
                <HearingDialog
                    hearing={hearing === 'new' ? null : hearing}
                    caseId={null}
                    cases={cases}
                    members={members}
                    onClose={closeHearing}
                />
            )}
            {examination !== null && (
                <ExaminationDialog
                    examination={examination === 'new' ? null : examination}
                    caseId={null}
                    cases={cases}
                    members={members}
                    onClose={closeExamination}
                />
            )}
        </>
    );
}

function PeriodInWords({ period }: Pick<Props, 'period'>) {
    return (
        <p className="tabular-nums">
            {formatPlainDate(period.start)} a {formatPlainDate(period.end)}
        </p>
    );
}

/** Which hearing or examination the dialog is open on. */
function useEditing() {
    const [hearing, setHearing] = useState<HearingView | 'new' | null>(null);
    const [examination, setExamination] = useState<ExaminationView | 'new' | null>(null);
    return { hearing, setHearing, examination, setExamination };
}

export default function Index({ firm, filters, period, hearings, examinations, cases, members, permissions }: Props) {
    const editing = useEditing();
    const canManage = permissions.can_manage;

    return (
        <ErpLayout
            firmName={firm.name}
            title={t.pageTitle}
            description={<PeriodInWords period={period} />}
            actions={
                <HeaderActions
                    canManage={canManage}
                    onHearing={() => editing.setHearing('new')}
                    onExamination={() => editing.setExamination('new')}
                />
            }
        >
            <Head title={`${t.pageTitle} — ActaZ`} />
            <div className="space-y-6">
                <FlashStatus className="" />
                <AgendaFilters filters={filters} cases={cases} members={members} />
                <Listings
                    kind={filters.kind}
                    hearings={hearings}
                    examinations={examinations}
                    onHearing={canManage ? editing.setHearing : undefined}
                    onExamination={canManage ? editing.setExamination : undefined}
                />
            </div>
            <AgendaDialogs
                hearing={editing.hearing}
                examination={editing.examination}
                cases={cases}
                members={members}
                closeHearing={() => editing.setHearing(null)}
                closeExamination={() => editing.setExamination(null)}
            />
        </ErpLayout>
    );
}
