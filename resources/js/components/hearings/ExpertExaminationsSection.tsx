import { useState } from 'react';

import { buttonClass } from '../agenda/ui';
import { formatPlainDate } from '../agenda/dates';
import { examinationStatusLabels, hearingStrings as t, labelOf } from '../../i18n/hearings';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import DerivedDeadlineDialog from './DerivedDeadlineDialog';
import ExaminationDialog from './ExaminationDialog';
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
            <dt className="text-xs text-slate-500">{label}</dt>
            <dd className="text-slate-800">{value ?? '—'}</dd>
        </div>
    );
}

/** "Perícias" section of the case dossier (#30). */
export default function ExpertExaminationsSection({
    caseId,
    examinations,
    members,
    derivedRules,
    canManage,
    canCreateDeadlines,
}: Props) {
    const [editing, setEditing] = useState<ExaminationView | 'new' | null>(null);
    const [deriving, setDeriving] = useState<ExaminationView | null>(null);

    return (
        <section aria-labelledby="case-examinations" className="rounded-xl border border-slate-200 bg-white p-6">
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
                <h2 id="case-examinations" className="text-base font-semibold text-slate-900">
                    {t.examinations}
                </h2>
                {canManage && (
                    <button type="button" className={buttonClass.primary} onClick={() => setEditing('new')}>
                        {t.newExamination}
                    </button>
                )}
            </div>

            {examinations.length === 0 ? (
                <p className="text-sm text-slate-600">{t.noExaminations}</p>
            ) : (
                <ul className="divide-y divide-slate-100">
                    {examinations.map((examination) => (
                        <li key={examination.id} className="flex flex-col gap-2 py-3 text-sm">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="font-medium text-slate-900">
                                    {examination.expert_name}
                                    {examination.specialty ? ` — ${examination.specialty}` : ''}
                                </span>
                                <div className="flex items-center gap-2">
                                    <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs text-slate-700">
                                        {labelOf(examinationStatusLabels, examination.status)}
                                    </span>
                                    {canManage && canCreateDeadlines && derivedRules.length > 0 && (
                                        <button
                                            type="button"
                                            className={buttonClass.small}
                                            aria-label={`${t.derived.button}: ${examination.expert_name}`}
                                            onClick={() => setDeriving(examination)}
                                        >
                                            {t.derived.button}
                                        </button>
                                    )}
                                    {canManage && (
                                        <button
                                            type="button"
                                            className={buttonClass.small}
                                            aria-label={`Editar perícia: ${examination.expert_name}`}
                                            onClick={() => setEditing(examination)}
                                        >
                                            Editar
                                        </button>
                                    )}
                                </div>
                            </div>
                            <dl className="grid gap-2 sm:grid-cols-3">
                                <Detail
                                    label={t.fields.appointmentOrderDate}
                                    value={
                                        examination.appointment_order_date
                                            ? formatPlainDate(examination.appointment_order_date)
                                            : null
                                    }
                                />
                                <Detail
                                    label={t.fields.examinationAt}
                                    value={
                                        examination.examination_date
                                            ? `${formatPlainDate(examination.examination_date)} ${examination.examination_time ?? ''}`
                                            : null
                                    }
                                />
                                <Detail label={t.fields.examinationPlace} value={examination.examination_place} />
                                <Detail
                                    label={t.fields.reportDueOn}
                                    value={
                                        examination.report_due_on ? formatPlainDate(examination.report_due_on) : null
                                    }
                                />
                                <Detail label={t.fields.assistantExpert} value={examination.assistant_expert_name} />
                                <Detail
                                    label={t.columns.fee}
                                    value={
                                        examination.fee_cents === null ? null : formatCurrencyBRL(examination.fee_cents)
                                    }
                                />
                                <Detail label={t.fields.responsible} value={examination.responsible_name} />
                            </dl>
                            {examination.notes && (
                                <p className="whitespace-pre-line text-slate-600">{examination.notes}</p>
                            )}
                        </li>
                    ))}
                </ul>
            )}

            {editing !== null && (
                <ExaminationDialog
                    examination={editing === 'new' ? null : editing}
                    caseId={caseId}
                    members={members}
                    onClose={() => setEditing(null)}
                />
            )}
            {deriving !== null && (
                <DerivedDeadlineDialog
                    examination={deriving}
                    rules={derivedRules}
                    members={members}
                    onClose={() => setDeriving(null)}
                />
            )}
        </section>
    );
}
