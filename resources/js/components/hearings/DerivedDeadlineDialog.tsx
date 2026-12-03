import { useForm } from '@inertiajs/react';
import { useEffect, useState, type FormEvent } from 'react';

import { Field, Modal, buttonClass, controlClass, describedBy } from '../agenda/ui';
import CalculationTrail, { type Calculation } from '../deadlines/CalculationTrail';
import { doublingLabels, hearingStrings as t, triggerKindLabels } from '../../i18n/hearings';
import type { DerivedRule, ExaminationView, MemberOption } from './types';

type Preview =
    | { ready: false }
    | { ready: true; error: string }
    | { ready: true; court_ref: string | null; calculation: Calculation };

interface Props {
    examination: ExaminationView;
    rules: DerivedRule[];
    members: MemberOption[];
    onClose: () => void;
}

/**
 * Creates a deadline derived from an expert examination (Art. 465 §1º or Art. 477 §1º CPC). The rule fixes the
 * length and citation; the user confirms the trigger; the server's deadline engine computes every date.
 */
export default function DerivedDeadlineDialog({ examination, rules, members, onClose }: Props) {
    const first = rules[0];
    const form = useForm({
        rule: first?.code ?? '',
        title: first?.title ?? '',
        trigger_kind: 'availability',
        trigger_date: '',
        doubled_reason: '',
        court_ref: '',
        assignee_id: examination.responsible_user_id ? String(examination.responsible_user_id) : '',
        soft_offset_days: '2',
    });
    const { data, setData, errors, processing } = form;
    const rule = rules.find((r) => r.code === data.rule) ?? first;
    const [preview, setPreview] = useState<Preview>({ ready: false });

    const chooseRule = (code: string) => {
        const next = rules.find((r) => r.code === code);
        setData((current) => ({ ...current, rule: code, title: next?.title ?? current.title }));
    };

    useEffect(() => {
        if (!rule || data.trigger_date === '') {
            setPreview({ ready: false });
            return;
        }
        const params = new URLSearchParams({
            legal_case_id: String(examination.legal_case_id),
            kind: 'procedural',
            unit: 'business_days',
            length: String(rule.length),
            trigger_kind: data.trigger_kind,
            trigger_date: data.trigger_date,
            soft_offset_days: data.soft_offset_days === '' ? '0' : data.soft_offset_days,
        });
        if (data.doubled_reason !== '') {
            params.set('doubled_reason', data.doubled_reason);
        }
        if (data.court_ref !== '') {
            params.set('court_ref', data.court_ref);
        }

        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            fetch(`/erp/juridico/prazos/calculo?${params.toString()}`, {
                headers: { Accept: 'application/json' },
                credentials: 'same-origin',
                signal: controller.signal,
            })
                .then((response) =>
                    response.ok
                        ? (response.json() as Promise<Preview>)
                        : { ready: true as const, error: 'Não foi possível calcular a prévia.' },
                )
                .then(setPreview)
                .catch(() => undefined);
        }, 300);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [
        examination.legal_case_id,
        rule,
        data.trigger_kind,
        data.trigger_date,
        data.doubled_reason,
        data.court_ref,
        data.soft_offset_days,
    ]);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/erp/juridico/pericias/${examination.id}/prazos`, { preserveScroll: true, onSuccess: onClose });
    };

    const triggerHint = rule ? t.derived.triggerHint(rule.trigger_event) : undefined;

    return (
        <Modal open titleId="derived-deadline-title" title={t.derived.title} onClose={onClose}>
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                <Field id="derived-rule" label={`${t.derived.rule}*`} error={errors.rule}>
                    <select
                        id="derived-rule"
                        className={controlClass}
                        value={data.rule}
                        onChange={(e) => chooseRule(e.target.value)}
                        aria-invalid={errors.rule ? true : undefined}
                        aria-describedby={describedBy('derived-rule', errors.rule)}
                    >
                        {rules.map((r) => (
                            <option key={r.code} value={r.code}>
                                {r.legal_basis} — {r.title}
                            </option>
                        ))}
                    </select>
                </Field>
                {rule && (
                    <p className="rounded-md bg-slate-50 p-2 text-xs text-slate-700">
                        {t.derived.length(rule.length)} · {rule.legal_basis}
                    </p>
                )}

                <Field id="derived-title" label={`${t.derived.deadlineTitle}*`} error={errors.title}>
                    <input
                        id="derived-title"
                        className={controlClass}
                        value={data.title}
                        onChange={(e) => setData('title', e.target.value)}
                        maxLength={200}
                        aria-invalid={errors.title ? true : undefined}
                        aria-describedby={describedBy('derived-title', errors.title)}
                    />
                </Field>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field id="derived-trigger-kind" label={`${t.derived.triggerKind}*`} error={errors.trigger_kind}>
                        <select
                            id="derived-trigger-kind"
                            className={controlClass}
                            value={data.trigger_kind}
                            onChange={(e) => setData('trigger_kind', e.target.value)}
                            aria-invalid={errors.trigger_kind ? true : undefined}
                            aria-describedby={describedBy('derived-trigger-kind', errors.trigger_kind)}
                        >
                            {Object.entries(triggerKindLabels).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field
                        id="derived-trigger-date"
                        label={`${t.derived.triggerDate}*`}
                        error={errors.trigger_date}
                        hint={triggerHint}
                    >
                        <input
                            id="derived-trigger-date"
                            type="date"
                            className={controlClass}
                            value={data.trigger_date}
                            onChange={(e) => setData('trigger_date', e.target.value)}
                            required
                            aria-invalid={errors.trigger_date ? true : undefined}
                            aria-describedby={describedBy('derived-trigger-date', errors.trigger_date, triggerHint)}
                        />
                    </Field>
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field id="derived-doubled" label={t.derived.doubled} error={errors.doubled_reason}>
                        <select
                            id="derived-doubled"
                            className={controlClass}
                            value={data.doubled_reason}
                            onChange={(e) => setData('doubled_reason', e.target.value)}
                            aria-invalid={errors.doubled_reason ? true : undefined}
                            aria-describedby={describedBy('derived-doubled', errors.doubled_reason)}
                        >
                            {Object.entries(doublingLabels).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field
                        id="derived-court"
                        label={t.derived.courtRef}
                        error={errors.court_ref}
                        hint={t.derived.courtHint}
                    >
                        <input
                            id="derived-court"
                            className={controlClass}
                            value={data.court_ref}
                            onChange={(e) => setData('court_ref', e.target.value)}
                            maxLength={40}
                            aria-invalid={errors.court_ref ? true : undefined}
                            aria-describedby={describedBy('derived-court', errors.court_ref, t.derived.courtHint)}
                        />
                    </Field>
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field id="derived-assignee" label={t.derived.assignee} error={errors.assignee_id}>
                        <select
                            id="derived-assignee"
                            className={controlClass}
                            value={data.assignee_id}
                            onChange={(e) => setData('assignee_id', e.target.value)}
                            aria-invalid={errors.assignee_id ? true : undefined}
                            aria-describedby={describedBy('derived-assignee', errors.assignee_id)}
                        >
                            <option value="">{t.noResponsible}</option>
                            {members.map((member) => (
                                <option key={member.id} value={member.id}>
                                    {member.name}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field id="derived-soft-offset" label={`${t.derived.softOffset}*`} error={errors.soft_offset_days}>
                        <input
                            id="derived-soft-offset"
                            type="number"
                            min={0}
                            max={30}
                            className={controlClass}
                            value={data.soft_offset_days}
                            onChange={(e) => setData('soft_offset_days', e.target.value)}
                            aria-invalid={errors.soft_offset_days ? true : undefined}
                            aria-describedby={describedBy('derived-soft-offset', errors.soft_offset_days)}
                        />
                    </Field>
                </div>

                <section aria-labelledby="derived-preview-title" aria-live="polite" className="flex flex-col gap-2">
                    <h2 id="derived-preview-title" className="text-sm font-semibold text-slate-800">
                        {t.derived.preview}
                    </h2>
                    {!preview.ready && <p className="text-xs text-slate-600">{t.derived.previewPending}</p>}
                    {preview.ready && 'error' in preview && <p className="text-xs text-red-700">{preview.error}</p>}
                    {preview.ready && 'calculation' in preview && (
                        <CalculationTrail calculation={preview.calculation} />
                    )}
                </section>

                <div className="flex justify-end gap-2 pt-2">
                    <button type="button" className={buttonClass.secondary} onClick={onClose}>
                        Cancelar
                    </button>
                    <button type="submit" className={buttonClass.primary} disabled={processing}>
                        {t.derived.save}
                    </button>
                </div>
            </form>
        </Modal>
    );
}
