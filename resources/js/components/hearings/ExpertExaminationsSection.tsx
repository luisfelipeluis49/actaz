import { useState } from 'react';

import { Badge, Button } from '@/components/ui';

import { formatPlainDate } from '../agenda/dates';
import { examinationStatusLabels, hearingStrings as t, labelOf } from '../../i18n/hearings';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import DerivedDeadlineDialog from './DerivedDeadlineDialog';
import ExaminationDialog from './ExaminationDialog';
import SectionCard from './section-card';
import type { DerivedRule, ExaminationView, MemberOption } from './types';

interface Props {
    caseId: number;
    examinations: ExaminationView[];
    members: MemberOption[];
    derivedRules: DerivedRule[];
    canManage: boolean;
    canCreateDeadlines: boolean;
}

function Detail({ label, value }: { label: string; value: string | null }) {
    return (
        <div>
            <dt className="text-xs text-foreground-muted">{label}</dt>
            <dd className="text-foreground tabular-nums">{value ?? '—'}</dd>
        </div>
    );
}

const plainDate = (value: string | null) => (value ? formatPlainDate(value) : null);

function ExaminationDetails({ examination: e }: { examination: ExaminationView }) {
    const examinationAt = e.examination_date
        ? `${formatPlainDate(e.examination_date)} ${e.examination_time ?? ''}`
        : null;
    return (
        <dl className="grid gap-2 sm:grid-cols-3">
            <Detail label={t.fields.appointmentOrderDate} value={plainDate(e.appointment_order_date)} />
            <Detail label={t.fields.examinationAt} value={examinationAt} />
            <Detail label={t.fields.examinationPlace} value={e.examination_place} />
            <Detail label={t.fields.reportDueOn} value={plainDate(e.report_due_on)} />
            <Detail label={t.fields.assistantExpert} value={e.assistant_expert_name} />
            <Detail label={t.columns.fee} value={e.fee_cents === null ? null : formatCurrencyBRL(e.fee_cents)} />
            <Detail label={t.fields.responsible} value={e.responsible_name} />
        </dl>
    );
}

interface RowProps {
    examination: ExaminationView;
    canManage: boolean;
    canDerive: boolean;
    onDerive: () => void;
    onEdit: () => void;
}

function ExaminationRow({ examination, canManage, canDerive, onDerive, onEdit }: RowProps) {
    return (
        <li className="flex flex-col gap-2 py-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-medium text-foreground">
                    {examination.expert_name}
                    {examination.specialty ? ` — ${examination.specialty}` : ''}
                </span>
                <div className="flex items-center gap-2">
                    <Badge>{labelOf(examinationStatusLabels, examination.status)}</Badge>
                    {canDerive && (
                        <Button
                            variant="secondary"
                            size="sm"
                            aria-label={`${t.derived.button}: ${examination.expert_name}`}
                            onClick={onDerive}
                        >
                            {t.derived.button}
                        </Button>
                    )}
                    {canManage && (
                        <Button
                            variant="secondary"
                            size="sm"
                            aria-label={`Editar perícia: ${examination.expert_name}`}
                            onClick={onEdit}
                        >
                            Editar
                        </Button>
                    )}
                </div>
            </div>
            <ExaminationDetails examination={examination} />
            {examination.notes && <p className="whitespace-pre-line text-foreground-muted">{examination.notes}</p>}
        </li>
    );
}

interface DialogsProps {
    caseId: number;
    members: MemberOption[];
    derivedRules: DerivedRule[];
    editing: ExaminationView | 'new' | null;
    deriving: ExaminationView | null;
    closeEditing: () => void;
    closeDeriving: () => void;
}

function ExaminationDialogs({ caseId, members, derivedRules, editing, deriving, ...close }: DialogsProps) {
    return (
        <>
            {editing !== null && (
                <ExaminationDialog
                    examination={editing === 'new' ? null : editing}
                    caseId={caseId}
                    members={members}
                    onClose={close.closeEditing}
                />
            )}
            {deriving !== null && (
                <DerivedDeadlineDialog
                    examination={deriving}
                    rules={derivedRules}
                    members={members}
                    onClose={close.closeDeriving}
                />
            )}
        </>
    );
}

/** "Perícias" section of the case dossier (#30). */
export default function ExpertExaminationsSection(props: Props) {
    const { caseId, examinations, members, derivedRules, canManage, canCreateDeadlines } = props;
    const [editing, setEditing] = useState<ExaminationView | 'new' | null>(null);
    const [deriving, setDeriving] = useState<ExaminationView | null>(null);
    const dialogState = { caseId, members, derivedRules, editing, deriving };

    return (
        <SectionCard
            headingId="case-examinations"
            title={t.examinations}
            newLabel={canManage ? t.newExamination : undefined}
            onNew={() => setEditing('new')}
            empty={t.noExaminations}
            isEmpty={examinations.length === 0}
            dialogs={
                <ExaminationDialogs
                    {...dialogState}
                    closeEditing={() => setEditing(null)}
                    closeDeriving={() => setDeriving(null)}
                />
            }
        >
            {examinations.map((examination) => (
                <ExaminationRow
                    key={examination.id}
                    examination={examination}
                    canManage={canManage}
                    canDerive={canManage && canCreateDeadlines && derivedRules.length > 0}
                    onDerive={() => setDeriving(examination)}
                    onEdit={() => setEditing(examination)}
                />
            ))}
        </SectionCard>
    );
}
