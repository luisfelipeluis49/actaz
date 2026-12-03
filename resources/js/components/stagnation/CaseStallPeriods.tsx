import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { buttonClass, controlClass } from '../agenda/ui';
import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { stagnationAlertMessage, stagnationStrings } from '../../i18n/stagnation';

/** The `stall_periods` prop built by `law::case_stall_periods::dossier_section` (#106). */
export interface StallPeriodsSection {
    enforcement_kind: string | null;
    unsuccessful_attempt_known_on: string | null;
    prescription_years: number | null;
    effective_prescription_years: number | null;
    plaintiff_pending_since: string | null;
    dates: {
        milestone: string;
        suspension_warning: string;
        suspension_end: string;
        prescription: string | null;
        prescription_years: number | null;
    } | null;
    notes: string[];
    alerts: {
        id: number;
        kind: string;
        stage: string | null;
        last_movement_on: string;
        days_without_movement: number;
        legal_date: string | null;
    }[];
    can_manage: boolean;
    today: string;
}

const t = stagnationStrings.stall;

function FieldError({ id, error }: { id: string; error?: string }) {
    return error ? (
        <p id={`${id}-error`} className="mt-1 text-sm text-red-700">
            {error}
        </p>
    ) : null;
}

function describedBy(id: string, error?: string): string {
    return error ? `${id}-hint ${id}-error` : `${id}-hint`;
}

/**
 * Statutory stall periods on the case dossier (#106): CPC Arts. 485 II/III and 921, Lei 6.830/1980 Art. 40.
 * Reads the `stall_periods` page prop itself, so `Cases/Show.tsx` only needs one import and one render line.
 */
export default function CaseStallPeriods({ caseId }: { caseId: number }) {
    const section = usePage<{ stall_periods?: StallPeriodsSection }>().props.stall_periods;
    const form = useForm({
        enforcement_kind: section?.enforcement_kind ?? '',
        unsuccessful_attempt_known_on: section?.unsuccessful_attempt_known_on ?? '',
        prescription_years: section?.prescription_years?.toString() ?? '',
        plaintiff_pending_since: section?.plaintiff_pending_since ?? '',
    });
    if (!section) {
        return null;
    }
    const { data, setData, errors, processing } = form;
    const enforcement = data.enforcement_kind !== '';

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((current) => ({
            enforcement_kind: current.enforcement_kind || null,
            unsuccessful_attempt_known_on: current.enforcement_kind
                ? current.unsuccessful_attempt_known_on || null
                : null,
            prescription_years:
                current.enforcement_kind && current.prescription_years !== ''
                    ? Number(current.prescription_years)
                    : null,
            plaintiff_pending_since: current.plaintiff_pending_since || null,
        }));
        form.put(`/erp/juridico/cases/${caseId}/prazos-legais-paralisacao`, { preserveScroll: true });
    };

    return (
        <section aria-labelledby="case-stall-periods" className="rounded-xl border border-slate-200 bg-white p-6">
            <h2 id="case-stall-periods" className="mb-2 text-base font-semibold text-slate-900">
                {t.title}
            </h2>
            <p className="mb-4 text-sm text-slate-600">{t.intro}</p>

            {section.notes.map((note) => (
                <p
                    key={note}
                    role="note"
                    className="mb-3 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-900"
                >
                    {t.notes[note] ?? note}
                </p>
            ))}

            {section.dates && (
                <dl className="mb-4 grid gap-4 sm:grid-cols-3">
                    <div>
                        <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">
                            {t.suspensionWarning}
                        </dt>
                        <dd className="mt-1 text-sm tabular-nums">
                            {formatPlainDateBR(section.dates.suspension_warning)}
                        </dd>
                    </div>
                    <div>
                        <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">
                            {t.suspensionEnd}
                        </dt>
                        <dd className="mt-1 text-sm tabular-nums">{formatPlainDateBR(section.dates.suspension_end)}</dd>
                    </div>
                    <div>
                        <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">
                            {t.prescription}
                        </dt>
                        <dd className="mt-1 text-sm font-semibold tabular-nums text-red-800">
                            {section.dates.prescription ? formatPlainDateBR(section.dates.prescription) : '—'}
                            {section.dates.prescription_years !== null && (
                                <span className="ml-1 font-normal text-slate-600">
                                    (1 ano + {t.yearsValue(section.dates.prescription_years)})
                                </span>
                            )}
                        </dd>
                    </div>
                </dl>
            )}

            <h3 className="mb-2 text-sm font-semibold text-slate-900">{t.openAlerts}</h3>
            {section.alerts.length === 0 ? (
                <p className="mb-4 text-sm text-slate-600">{t.noAlerts}</p>
            ) : (
                <ul className="mb-4 space-y-2 text-sm">
                    {section.alerts.map((alert) => (
                        <li key={alert.id} className="rounded-md border border-amber-200 bg-amber-50 px-3 py-2">
                            <span className="block text-xs font-medium text-slate-700">
                                {stagnationStrings.kinds[alert.kind] ?? alert.kind}
                            </span>
                            <span className="text-amber-900">
                                {alert.kind === 'threshold'
                                    ? stagnationStrings.daysValue(alert.days_without_movement)
                                    : stagnationAlertMessage(alert, formatPlainDateBR)}
                            </span>
                        </li>
                    ))}
                </ul>
            )}

            {section.can_manage && (
                <form onSubmit={submit} className="space-y-4" noValidate>
                    <div>
                        <label htmlFor="enforcement_kind" className="block text-sm font-medium text-slate-700">
                            {t.enforcementKind}
                        </label>
                        <select
                            id="enforcement_kind"
                            className={controlClass}
                            value={data.enforcement_kind}
                            onChange={(e) => setData('enforcement_kind', e.target.value)}
                            aria-invalid={Boolean(errors.enforcement_kind)}
                            aria-describedby={errors.enforcement_kind ? 'enforcement_kind-error' : undefined}
                        >
                            <option value="">{t.enforcementNone}</option>
                            {Object.entries(t.enforcementKinds).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                        <FieldError id="enforcement_kind" error={errors.enforcement_kind} />
                    </div>

                    {enforcement && (
                        <>
                            <div>
                                <label
                                    htmlFor="unsuccessful_attempt_known_on"
                                    className="block text-sm font-medium text-slate-700"
                                >
                                    {t.milestone}
                                </label>
                                <input
                                    id="unsuccessful_attempt_known_on"
                                    type="date"
                                    max={section.today}
                                    className={controlClass}
                                    value={data.unsuccessful_attempt_known_on}
                                    onChange={(e) => setData('unsuccessful_attempt_known_on', e.target.value)}
                                    aria-invalid={Boolean(errors.unsuccessful_attempt_known_on)}
                                    aria-describedby={describedBy(
                                        'unsuccessful_attempt_known_on',
                                        errors.unsuccessful_attempt_known_on,
                                    )}
                                />
                                <p id="unsuccessful_attempt_known_on-hint" className="mt-1 text-xs text-slate-500">
                                    {t.milestoneHint}
                                </p>
                                <FieldError
                                    id="unsuccessful_attempt_known_on"
                                    error={errors.unsuccessful_attempt_known_on}
                                />
                            </div>
                            <div>
                                <label
                                    htmlFor="prescription_years"
                                    className="block text-sm font-medium text-slate-700"
                                >
                                    {t.prescriptionYears}
                                </label>
                                <input
                                    id="prescription_years"
                                    type="number"
                                    min={1}
                                    max={20}
                                    inputMode="numeric"
                                    className={controlClass}
                                    value={data.prescription_years}
                                    onChange={(e) => setData('prescription_years', e.target.value)}
                                    aria-invalid={Boolean(errors.prescription_years)}
                                    aria-describedby={describedBy('prescription_years', errors.prescription_years)}
                                />
                                <p id="prescription_years-hint" className="mt-1 text-xs text-slate-500">
                                    {t.prescriptionYearsHint}
                                </p>
                                <FieldError id="prescription_years" error={errors.prescription_years} />
                            </div>
                        </>
                    )}

                    <div>
                        <label htmlFor="plaintiff_pending_since" className="block text-sm font-medium text-slate-700">
                            {t.pendingSince}
                        </label>
                        <input
                            id="plaintiff_pending_since"
                            type="date"
                            max={section.today}
                            className={controlClass}
                            value={data.plaintiff_pending_since}
                            onChange={(e) => setData('plaintiff_pending_since', e.target.value)}
                            aria-invalid={Boolean(errors.plaintiff_pending_since)}
                            aria-describedby={describedBy('plaintiff_pending_since', errors.plaintiff_pending_since)}
                        />
                        <p id="plaintiff_pending_since-hint" className="mt-1 text-xs text-slate-500">
                            {t.pendingSinceHint}
                        </p>
                        <FieldError id="plaintiff_pending_since" error={errors.plaintiff_pending_since} />
                    </div>

                    <button type="submit" disabled={processing} className={buttonClass.primary}>
                        {t.save}
                    </button>
                </form>
            )}
        </section>
    );
}
