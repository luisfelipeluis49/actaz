import { Head, Link, router, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';

import { formatPlainDate } from '../../../../components/agenda/dates';
import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import ExaminationDialog from '../../../../components/hearings/ExaminationDialog';
import HearingDialog from '../../../../components/hearings/HearingDialog';
import type { CaseOption, ExaminationView, HearingView, MemberOption } from '../../../../components/hearings/types';
import {
    examinationStatusLabels,
    hearingModeLabels,
    hearingStatusLabels,
    hearingStrings as t,
    hearingTypeLabels,
    labelOf,
} from '../../../../i18n/hearings';
import { formatCurrencyBRL } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Filters {
    kind: string | null;
    status: string | null;
    responsible_user_id: number | null;
    legal_case_id: number | null;
    from: string | null;
    to: string | null;
}

interface Props {
    firm: { id: number; name: string };
    filters: Filters;
    period: { start: string; end: string };
    today: string;
    hearings: HearingView[];
    examinations: ExaminationView[];
    cases: CaseOption[];
    members: MemberOption[];
    permissions: { can_manage: boolean; can_create_deadlines: boolean };
}

const STATUS_OPTIONS: Record<string, string> = { ...hearingStatusLabels, ...examinationStatusLabels };

function CaseLink({ id, title, number }: { id: number; title: string | null; number: string | null }) {
    return (
        <Link
            href={`/erp/juridico/cases/${id}`}
            className="text-indigo-700 underline hover:text-indigo-900 focus-visible:outline-2 focus-visible:outline-indigo-600"
        >
            {number ? `${number} — ${title ?? ''}` : (title ?? `#${id}`)}
        </Link>
    );
}

export default function Index({ firm, filters, period, hearings, examinations, cases, members, permissions }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const [values, setValues] = useState({
        kind: filters.kind ?? 'all',
        status: filters.status ?? '',
        responsible_user_id: filters.responsible_user_id ? String(filters.responsible_user_id) : '',
        legal_case_id: filters.legal_case_id ? String(filters.legal_case_id) : '',
        from: period.start,
        to: period.end,
    });
    const [editingHearing, setEditingHearing] = useState<HearingView | 'new' | null>(null);
    const [editingExamination, setEditingExamination] = useState<ExaminationView | 'new' | null>(null);

    const apply = (event: FormEvent) => {
        event.preventDefault();
        const query = Object.fromEntries(Object.entries(values).filter(([, value]) => value !== '' && value !== 'all'));
        router.get('/erp/juridico/audiencias-pericias', query, { preserveState: true });
    };

    const set = (key: keyof typeof values) => (value: string) => setValues((current) => ({ ...current, [key]: value }));
    const showHearings = filters.kind !== 'expert_examination';
    const showExaminations = filters.kind !== 'hearing';

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <form
                onSubmit={apply}
                className="mb-6 rounded-xl border border-slate-200 bg-white p-4"
                aria-label={t.filters.legend}
            >
                <fieldset className="grid gap-3 md:grid-cols-3 xl:grid-cols-6">
                    <legend className="sr-only">{t.filters.legend}</legend>
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.filters.kind}
                        <select
                            className={controlClass}
                            value={values.kind}
                            onChange={(e) => set('kind')(e.target.value)}
                        >
                            <option value="all">{t.filters.all}</option>
                            <option value="hearing">{t.filters.hearing}</option>
                            <option value="expert_examination">{t.filters.examination}</option>
                        </select>
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.filters.status}
                        <select
                            className={controlClass}
                            value={values.status}
                            onChange={(e) => set('status')(e.target.value)}
                        >
                            <option value="">{t.filters.anyStatus}</option>
                            {Object.entries(STATUS_OPTIONS).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.filters.responsible}
                        <select
                            className={controlClass}
                            value={values.responsible_user_id}
                            onChange={(e) => set('responsible_user_id')(e.target.value)}
                        >
                            <option value="">{t.filters.anyone}</option>
                            {members.map((member) => (
                                <option key={member.id} value={member.id}>
                                    {member.name}
                                </option>
                            ))}
                        </select>
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.filters.case}
                        <select
                            className={controlClass}
                            value={values.legal_case_id}
                            onChange={(e) => set('legal_case_id')(e.target.value)}
                        >
                            <option value="">{t.filters.anyCase}</option>
                            {cases.map((legalCase) => (
                                <option key={legalCase.id} value={legalCase.id}>
                                    {legalCase.case_number
                                        ? `${legalCase.case_number} — ${legalCase.title}`
                                        : legalCase.title}
                                </option>
                            ))}
                        </select>
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.filters.from}
                        <input
                            type="date"
                            className={controlClass}
                            value={values.from}
                            onChange={(e) => set('from')(e.target.value)}
                        />
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.filters.to}
                        <input
                            type="date"
                            className={controlClass}
                            value={values.to}
                            onChange={(e) => set('to')(e.target.value)}
                        />
                    </label>
                </fieldset>
                <div className="mt-3 flex flex-wrap gap-2">
                    <button type="submit" className={buttonClass.primary}>
                        {t.filters.apply}
                    </button>
                    <Link href="/erp/juridico/audiencias-pericias" className={buttonClass.secondary}>
                        {t.filters.clear}
                    </Link>
                    {permissions.can_manage && (
                        <>
                            <button
                                type="button"
                                className={buttonClass.secondary}
                                onClick={() => setEditingHearing('new')}
                            >
                                {t.newHearing}
                            </button>
                            <button
                                type="button"
                                className={buttonClass.secondary}
                                onClick={() => setEditingExamination('new')}
                            >
                                {t.newExamination}
                            </button>
                        </>
                    )}
                </div>
            </form>

            <p className="mb-4 text-sm text-slate-600">
                {formatPlainDate(period.start)} a {formatPlainDate(period.end)}
            </p>

            {showHearings && (
                <section
                    aria-labelledby="hearings-title"
                    className="mb-6 rounded-xl border border-slate-200 bg-white p-6"
                >
                    <h2 id="hearings-title" className="mb-4 text-base font-semibold text-slate-900">
                        {t.hearings}
                    </h2>
                    {hearings.length === 0 ? (
                        <p className="text-sm text-slate-600">{t.noHearingsInPeriod}</p>
                    ) : (
                        <div className="overflow-x-auto">
                            <table className="min-w-full divide-y divide-slate-200 text-sm">
                                <thead className="text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                                    <tr>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.date}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.type}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.case}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.place}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.responsible}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.status}
                                        </th>
                                        {permissions.can_manage && (
                                            <th scope="col" className="py-2">
                                                {t.columns.actions}
                                            </th>
                                        )}
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-slate-100">
                                    {hearings.map((hearing) => (
                                        <tr key={hearing.id}>
                                            <td className="py-2 pr-4 font-medium text-slate-900">
                                                {formatPlainDate(hearing.date)} {hearing.start_time}
                                                {hearing.end_time ? `–${hearing.end_time}` : ''}
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {labelOf(hearingTypeLabels, hearing.hearing_type)}
                                            </td>
                                            <td className="py-2 pr-4">
                                                <CaseLink
                                                    id={hearing.legal_case_id}
                                                    title={hearing.case_title}
                                                    number={hearing.case_number}
                                                />
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {labelOf(hearingModeLabels, hearing.mode)}
                                                {hearing.location && (
                                                    <span className="block break-words">{hearing.location}</span>
                                                )}
                                                {hearing.link && (
                                                    <a
                                                        href={hearing.link}
                                                        target="_blank"
                                                        rel="noreferrer noopener"
                                                        className="block break-all text-indigo-700 underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                                    >
                                                        {hearing.link}
                                                    </a>
                                                )}
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {hearing.responsible_name ?? '—'}
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {labelOf(hearingStatusLabels, hearing.status)}
                                            </td>
                                            {permissions.can_manage && (
                                                <td className="py-2">
                                                    <button
                                                        type="button"
                                                        className={buttonClass.small}
                                                        aria-label={`Editar audiência de ${formatPlainDate(hearing.date)}`}
                                                        onClick={() => setEditingHearing(hearing)}
                                                    >
                                                        Editar
                                                    </button>
                                                </td>
                                            )}
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>
            )}

            {showExaminations && (
                <section
                    aria-labelledby="examinations-title"
                    className="rounded-xl border border-slate-200 bg-white p-6"
                >
                    <h2 id="examinations-title" className="mb-4 text-base font-semibold text-slate-900">
                        {t.examinations}
                    </h2>
                    {examinations.length === 0 ? (
                        <p className="text-sm text-slate-600">{t.noExaminationsInPeriod}</p>
                    ) : (
                        <div className="overflow-x-auto">
                            <table className="min-w-full divide-y divide-slate-200 text-sm">
                                <thead className="text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                                    <tr>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.examination}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.reportDue}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.expert}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.case}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.fee}
                                        </th>
                                        <th scope="col" className="py-2 pr-4">
                                            {t.columns.status}
                                        </th>
                                        {permissions.can_manage && (
                                            <th scope="col" className="py-2">
                                                {t.columns.actions}
                                            </th>
                                        )}
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-slate-100">
                                    {examinations.map((examination) => (
                                        <tr key={examination.id}>
                                            <td className="py-2 pr-4 text-slate-900">
                                                {examination.examination_date
                                                    ? `${formatPlainDate(examination.examination_date)} ${examination.examination_time ?? ''}`
                                                    : t.noDate}
                                                {examination.examination_place && (
                                                    <span className="block break-words text-slate-600">
                                                        {examination.examination_place}
                                                    </span>
                                                )}
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {examination.report_due_on
                                                    ? formatPlainDate(examination.report_due_on)
                                                    : '—'}
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {examination.expert_name}
                                                {examination.specialty && (
                                                    <span className="block text-slate-600">
                                                        {examination.specialty}
                                                    </span>
                                                )}
                                            </td>
                                            <td className="py-2 pr-4">
                                                <CaseLink
                                                    id={examination.legal_case_id}
                                                    title={examination.case_title}
                                                    number={examination.case_number}
                                                />
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {examination.fee_cents === null
                                                    ? '—'
                                                    : formatCurrencyBRL(examination.fee_cents)}
                                            </td>
                                            <td className="py-2 pr-4 text-slate-700">
                                                {labelOf(examinationStatusLabels, examination.status)}
                                            </td>
                                            {permissions.can_manage && (
                                                <td className="py-2">
                                                    <button
                                                        type="button"
                                                        className={buttonClass.small}
                                                        aria-label={`Editar perícia: ${examination.expert_name}`}
                                                        onClick={() => setEditingExamination(examination)}
                                                    >
                                                        Editar
                                                    </button>
                                                </td>
                                            )}
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>
            )}

            {editingHearing !== null && (
                <HearingDialog
                    hearing={editingHearing === 'new' ? null : editingHearing}
                    caseId={null}
                    cases={cases}
                    members={members}
                    onClose={() => setEditingHearing(null)}
                />
            )}
            {editingExamination !== null && (
                <ExaminationDialog
                    examination={editingExamination === 'new' ? null : editingExamination}
                    caseId={null}
                    cases={cases}
                    members={members}
                    onClose={() => setEditingExamination(null)}
                />
            )}
        </ErpLayout>
    );
}
