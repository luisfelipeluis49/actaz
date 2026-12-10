import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { outcomeLabels, outcomeOptions, outcomeText as t } from '../../i18n/jurimetria';
import { formatIsoDateBR } from '../../i18n/cases';
import { buttonClass, controlClass } from '../agenda/ui';

export interface CaseOutcomeView {
    outcome: string | null;
    outcome_at: string | null;
    outcome_amount: string | null;
    revision: number;
}

/**
 * Case outcome on the dossier (#71, #186). The form posts back the `revision` it was rendered with, so a stale tab is
 * refused by the server instead of overwriting a newer outcome.
 */
export default function CaseOutcomePanel({
    caseId,
    legalCase,
    canManage,
}: {
    caseId: number;
    legalCase: CaseOutcomeView;
    canManage: boolean;
}) {
    const form = useForm({
        revision: legalCase.revision,
        outcome: legalCase.outcome ?? '',
        outcome_at: legalCase.outcome_at ?? '',
        outcome_amount: legalCase.outcome_amount ?? '',
    });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/cases/${caseId}/desfecho`, {
            preserveScroll: true,
        });
    };

    return (
        <section aria-labelledby="case-outcome" className="rounded-xl border border-slate-200 bg-white p-6">
            <h2 id="case-outcome" className="mb-2 text-base font-semibold text-slate-900">
                {t.title}
            </h2>
            <p className="mb-4 text-sm text-slate-600">{t.intro}</p>

            {legalCase.outcome ? (
                <dl className="mb-4 grid gap-3 sm:grid-cols-3">
                    <div>
                        <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">{t.outcome}</dt>
                        <dd className="mt-1 text-sm font-semibold">
                            {outcomeLabels[legalCase.outcome] ?? legalCase.outcome}
                        </dd>
                    </div>
                    <div>
                        <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">{t.at}</dt>
                        <dd className="mt-1 text-sm tabular-nums">
                            {legalCase.outcome_at ? formatIsoDateBR(legalCase.outcome_at) : '—'}
                        </dd>
                    </div>
                    <div>
                        <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">{t.amount}</dt>
                        <dd className="mt-1 text-sm tabular-nums">{legalCase.outcome_amount ?? '—'}</dd>
                    </div>
                </dl>
            ) : (
                <p className="mb-4 text-sm text-slate-600">{t.none}</p>
            )}

            {canManage && (
                <form onSubmit={submit} noValidate className="grid gap-4 sm:grid-cols-3">
                    <div className="flex flex-col gap-1">
                        <label htmlFor="outcome" className="text-sm font-medium text-slate-700">
                            {t.outcome}
                        </label>
                        <select
                            id="outcome"
                            className={controlClass}
                            value={data.outcome}
                            onChange={(e) => setData('outcome', e.target.value)}
                            aria-invalid={errors.outcome ? true : undefined}
                        >
                            <option value="">{t.noOutcome}</option>
                            {outcomeOptions.map((option) => (
                                <option key={option.value} value={option.value}>
                                    {option.label}
                                </option>
                            ))}
                        </select>
                        {errors.outcome && <p className="text-sm text-red-700">{errors.outcome}</p>}
                    </div>
                    <div className="flex flex-col gap-1">
                        <label htmlFor="outcome_at" className="text-sm font-medium text-slate-700">
                            {t.at}
                        </label>
                        <input
                            id="outcome_at"
                            type="date"
                            className={controlClass}
                            value={data.outcome_at}
                            onChange={(e) => setData('outcome_at', e.target.value)}
                            aria-invalid={errors.outcome_at ? true : undefined}
                        />
                        {errors.outcome_at && <p className="text-sm text-red-700">{errors.outcome_at}</p>}
                    </div>
                    <div className="flex flex-col gap-1">
                        <label htmlFor="outcome_amount" className="text-sm font-medium text-slate-700">
                            {t.amount}
                        </label>
                        <input
                            id="outcome_amount"
                            inputMode="decimal"
                            className={controlClass}
                            value={data.outcome_amount}
                            onChange={(e) => setData('outcome_amount', e.target.value)}
                            aria-describedby="outcome_amount-hint"
                            aria-invalid={errors.outcome_amount ? true : undefined}
                        />
                        <p id="outcome_amount-hint" className="text-xs text-slate-500">
                            {t.amountHint}
                        </p>
                        {errors.outcome_amount && <p className="text-sm text-red-700">{errors.outcome_amount}</p>}
                    </div>
                    {errors.revision && (
                        <p role="alert" className="text-sm text-red-700 sm:col-span-3">
                            {errors.revision}
                        </p>
                    )}
                    <div className="sm:col-span-3">
                        <button type="submit" disabled={processing} className={buttonClass.primary}>
                            {processing ? t.saving : t.save}
                        </button>
                        <p className="mt-2 text-xs text-slate-500">
                            {t.clearHint} {t.staleHint}
                        </p>
                    </div>
                </form>
            )}
        </section>
    );
}
