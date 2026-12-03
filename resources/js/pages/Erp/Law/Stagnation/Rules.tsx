import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Field, buttonClass, controlClass, describedBy } from '../../../../components/agenda/ui';
import { stagnationStrings } from '../../../../i18n/stagnation';
import ErpLayout from '../../../../layouts/ErpLayout';

const t = stagnationStrings.rules;

interface RuleRow {
    id: number;
    practice_area: string | null;
    label: string;
    days: number;
}

interface Props {
    firm: { id: number; name: string };
    rules: RuleRow[];
    practice_areas: { value: string; label: string }[];
}

function RuleEditor({ rule }: { rule: RuleRow }) {
    const form = useForm({ days: String(rule.days) });
    const { data, setData, errors, processing } = form;
    const id = `stagnation-rule-${rule.id}`;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/processos-parados/regras/${rule.id}`, {
            preserveScroll: true,
        });
    };
    const destroy = () => {
        if (window.confirm(t.confirmRemove)) {
            router.delete(`/erp/juridico/processos-parados/regras/${rule.id}`, {
                preserveScroll: true,
            });
        }
    };

    return (
        <li className="rounded-xl border border-slate-200 bg-white p-4">
            <form onSubmit={submit} noValidate className="flex flex-wrap items-end gap-3">
                <div className="min-w-56 grow">
                    <Field id={id} label={`${rule.label} — ${t.days}`} error={errors.days}>
                        <input
                            id={id}
                            type="number"
                            inputMode="numeric"
                            min={7}
                            max={730}
                            className={controlClass}
                            value={data.days}
                            onChange={(e) => setData('days', e.target.value)}
                            required
                            aria-invalid={errors.days ? true : undefined}
                            aria-describedby={describedBy(id, errors.days)}
                        />
                    </Field>
                </div>
                <button type="submit" className={buttonClass.primary} disabled={processing}>
                    {t.save}
                    <span className="sr-only">: {rule.label}</span>
                </button>
                <button type="button" className={buttonClass.danger} onClick={destroy}>
                    {t.remove}
                    <span className="sr-only">: {rule.label}</span>
                </button>
            </form>
        </li>
    );
}

/** Adds the firm default or an area override; remounted (fresh defaults) whenever the rule list changes. */
function NewRuleForm({ hasDefault, available }: { hasDefault: boolean; available: Props['practice_areas'] }) {
    const form = useForm({
        practice_area: hasDefault ? (available[0]?.value ?? '') : '',
        days: '60',
    });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/processos-parados/regras', {
            preserveScroll: true,
        });
    };

    return (
        <form
            onSubmit={submit}
            noValidate
            className="flex flex-wrap items-end gap-3 rounded-xl border border-slate-200 bg-white p-4"
        >
            <div className="min-w-56 grow">
                <Field id="stagnation-new-area" label={t.area} error={errors.practice_area}>
                    <select
                        id="stagnation-new-area"
                        className={controlClass}
                        value={data.practice_area}
                        onChange={(e) => setData('practice_area', e.target.value)}
                        aria-invalid={errors.practice_area ? true : undefined}
                        aria-describedby={describedBy('stagnation-new-area', errors.practice_area)}
                    >
                        {!hasDefault && <option value="">{t.defaultArea}</option>}
                        {available.map((area) => (
                            <option key={area.value} value={area.value}>
                                {area.label}
                            </option>
                        ))}
                    </select>
                </Field>
            </div>
            <div className="w-48">
                <Field id="stagnation-new-days" label={t.days} error={errors.days}>
                    <input
                        id="stagnation-new-days"
                        type="number"
                        inputMode="numeric"
                        min={7}
                        max={730}
                        className={controlClass}
                        value={data.days}
                        onChange={(e) => setData('days', e.target.value)}
                        required
                        aria-invalid={errors.days ? true : undefined}
                        aria-describedby={describedBy('stagnation-new-days', errors.days)}
                    />
                </Field>
            </div>
            <button type="submit" className={buttonClass.primary} disabled={processing}>
                {t.create}
            </button>
        </form>
    );
}

export default function StagnationRules({ firm, rules, practice_areas }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const hasDefault = rules.some((rule) => rule.practice_area === null);
    const available = practice_areas.filter((area) => !rules.some((rule) => rule.practice_area === area.value));
    const canAdd = !hasDefault || available.length > 0;

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <div className="mb-6 flex max-w-3xl flex-col gap-3">
                <p className="text-sm text-slate-600">{t.intro}</p>
                <Link href="/erp/juridico/processos-parados" className="text-sm text-indigo-700 hover:underline">
                    {t.back}
                </Link>
            </div>

            <section aria-labelledby="stagnation-rules-list" className="mb-8 max-w-3xl">
                <h2 id="stagnation-rules-list" className="sr-only">
                    {t.title}
                </h2>
                {rules.length === 0 ? (
                    <p className="rounded-xl border border-amber-200 bg-amber-50 p-4 text-sm text-amber-900">
                        {t.empty}
                    </p>
                ) : (
                    <ul className="flex flex-col gap-3">
                        {rules.map((rule) => (
                            <RuleEditor key={`${rule.id}-${rule.days}`} rule={rule} />
                        ))}
                    </ul>
                )}
            </section>

            {canAdd && (
                <section aria-labelledby="stagnation-rule-new" className="max-w-3xl">
                    <h2 id="stagnation-rule-new" className="mb-3 text-base font-semibold text-slate-900">
                        {t.add}
                    </h2>
                    <NewRuleForm
                        key={rules.map((rule) => rule.id).join('-')}
                        hasDefault={hasDefault}
                        available={available}
                    />
                </section>
            )}
        </ErpLayout>
    );
}
