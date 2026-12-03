import { useState } from 'react';

import { buttonClass } from '../agenda/ui';
import { formatPlainDate } from '../agenda/dates';
import {
    hearingModeLabels,
    hearingStatusLabels,
    hearingStrings as t,
    hearingTypeLabels,
    labelOf,
} from '../../i18n/hearings';
import HearingDialog from './HearingDialog';
import type { HearingView, MemberOption } from './types';

interface Props {
    caseId: number;
    hearings: HearingView[];
    members: MemberOption[];
    canManage: boolean;
}

/** "Audiências" section of the case dossier (#30). */
export default function HearingsSection({ caseId, hearings, members, canManage }: Props) {
    const [editing, setEditing] = useState<HearingView | 'new' | null>(null);

    return (
        <section aria-labelledby="case-hearings" className="rounded-xl border border-slate-200 bg-white p-6">
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
                <h2 id="case-hearings" className="text-base font-semibold text-slate-900">
                    {t.hearings}
                </h2>
                {canManage && (
                    <button type="button" className={buttonClass.primary} onClick={() => setEditing('new')}>
                        {t.newHearing}
                    </button>
                )}
            </div>

            {hearings.length === 0 ? (
                <p className="text-sm text-slate-600">{t.noHearings}</p>
            ) : (
                <ul className="divide-y divide-slate-100">
                    {hearings.map((hearing) => (
                        <li key={hearing.id} className="flex flex-wrap items-start justify-between gap-2 py-3 text-sm">
                            <div className="flex flex-col gap-0.5">
                                <span className="font-medium text-slate-900">
                                    {labelOf(hearingTypeLabels, hearing.hearing_type)}
                                </span>
                                <span className="text-slate-700">
                                    {formatPlainDate(hearing.date)} · {hearing.start_time}
                                    {hearing.end_time ? `–${hearing.end_time}` : ''} ·{' '}
                                    {labelOf(hearingModeLabels, hearing.mode)}
                                </span>
                                {hearing.location && (
                                    <span className="break-words text-slate-600">{hearing.location}</span>
                                )}
                                {hearing.link && (
                                    <a
                                        href={hearing.link}
                                        target="_blank"
                                        rel="noreferrer noopener"
                                        className="break-all text-indigo-700 underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                    >
                                        {hearing.link}
                                    </a>
                                )}
                                {hearing.responsible_name && (
                                    <span className="text-slate-600">{hearing.responsible_name}</span>
                                )}
                                {hearing.outcome_notes && (
                                    <span className="whitespace-pre-line text-slate-600">{hearing.outcome_notes}</span>
                                )}
                            </div>
                            <div className="flex items-center gap-2">
                                <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs text-slate-700">
                                    {labelOf(hearingStatusLabels, hearing.status)}
                                </span>
                                {canManage && (
                                    <button
                                        type="button"
                                        className={buttonClass.small}
                                        aria-label={`Editar audiência de ${formatPlainDate(hearing.date)}`}
                                        onClick={() => setEditing(hearing)}
                                    >
                                        Editar
                                    </button>
                                )}
                            </div>
                        </li>
                    ))}
                </ul>
            )}

            {editing !== null && (
                <HearingDialog
                    hearing={editing === 'new' ? null : editing}
                    caseId={caseId}
                    members={members}
                    onClose={() => setEditing(null)}
                />
            )}
        </section>
    );
}
