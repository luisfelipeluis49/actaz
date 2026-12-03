import { useForm } from '@inertiajs/react';
import { useEffect, useState, type FormEvent } from 'react';

import { Field, Modal, buttonClass, controlClass, describedBy } from '../agenda/ui';
import { formatPlainDate } from '../agenda/dates';
import CalculationTrail, { type Calculation } from '../deadlines/CalculationTrail';
import { hearingStrings } from '../../i18n/hearings';
import type { HearingRule, HearingView, MemberOption } from './types';

const t = hearingStrings.backward;

type Preview =
    | { ready: false }
    | { ready: true; error: string }
    | { ready: true; court_ref: string | null; calculation: Calculation };

interface Props {
    hearing: HearingView;
    rules: HearingRule[];
    members: MemberOption[];
    onClose: () => void;
}

/**
 * Creates a deadline counted back from a hearing (Arts. 334 §5º, 455 §1º and 477 caput and §4º CPC; #103). The rule
 * fixes the length and citation, the hearing gives the event date, and the server's deadline engine computes every
 * date; the preview uses the hearing's local day (the server recomputes it in the court's time zone on save).
 */
export default function HearingDeadlineDialog({ hearing, rules, members, onClose }: Props) {
    const first = rules[0];
    const form = useForm({
        rule: first?.code ?? '',
        title: first?.title ?? '',
        court_ref: '',
        assignee_id: hearing.responsible_user_id ? String(hearing.responsible_user_id) : '',
        soft_offset_days: '2',
    });
    const { data, setData, errors, processing } = form;
    const rule = rules.find((r) => r.code === data.rule) ?? first;
    const [preview, setPreview] = useState<Preview>({ ready: false });

    const chooseRule = (code: string) => {
        const next = rules.find((r) => r.code === code);
        setData((current) => ({
            ...current,
            rule: code,
            title: next?.title ?? current.title,
        }));
    };

    useEffect(() => {
        if (!rule) {
            return;
        }
        const params = new URLSearchParams({
            legal_case_id: String(hearing.legal_case_id),
            kind: 'procedural',
            unit: 'business_days',
            length: String(rule.length),
            trigger_kind: 'backward_from_event',
            trigger_date: hearing.date,
            soft_offset_days: data.soft_offset_days === '' ? '0' : data.soft_offset_days,
        });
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
                        : {
                              ready: true as const,
                              error: 'Não foi possível calcular a prévia.',
                          },
                )
                .then(setPreview)
                .catch(() => undefined);
        }, 300);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [hearing.legal_case_id, hearing.date, rule, data.court_ref, data.soft_offset_days]);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/erp/juridico/audiencias/${hearing.id}/prazos`, {
            preserveScroll: true,
            onSuccess: onClose,
        });
    };

    return (
        <Modal open titleId="hearing-deadline-title" title={t.title} onClose={onClose}>
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                <p className="text-sm text-slate-700">{t.intro}</p>
                {rules.length === 0 ? (
                    <p className="text-sm text-slate-600">{t.noRules}</p>
                ) : (
                    <>
                        <Field id="hearing-deadline-rule" label={`${t.rule}*`} error={errors.rule}>
                            <select
                                id="hearing-deadline-rule"
                                className={controlClass}
                                value={data.rule}
                                onChange={(e) => chooseRule(e.target.value)}
                                aria-invalid={errors.rule ? true : undefined}
                                aria-describedby={describedBy('hearing-deadline-rule', errors.rule)}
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
                                {t.length(rule.length)} ({formatPlainDate(hearing.date)}) · {rule.legal_basis} ·{' '}
                                {t.actor(rule.actor)}
                            </p>
                        )}

                        <Field id="hearing-deadline-name" label={`${t.deadlineTitle}*`} error={errors.title}>
                            <input
                                id="hearing-deadline-name"
                                className={controlClass}
                                value={data.title}
                                onChange={(e) => setData('title', e.target.value)}
                                maxLength={200}
                                required
                                aria-invalid={errors.title ? true : undefined}
                                aria-describedby={describedBy('hearing-deadline-name', errors.title)}
                            />
                        </Field>

                        <div className="grid gap-4 sm:grid-cols-2">
                            <Field
                                id="hearing-deadline-court"
                                label={t.courtRef}
                                error={errors.court_ref}
                                hint={t.courtHint}
                            >
                                <input
                                    id="hearing-deadline-court"
                                    className={controlClass}
                                    value={data.court_ref}
                                    onChange={(e) => setData('court_ref', e.target.value)}
                                    maxLength={40}
                                    aria-invalid={errors.court_ref ? true : undefined}
                                    aria-describedby={describedBy(
                                        'hearing-deadline-court',
                                        errors.court_ref,
                                        t.courtHint,
                                    )}
                                />
                            </Field>
                            <Field id="hearing-deadline-assignee" label={t.assignee} error={errors.assignee_id}>
                                <select
                                    id="hearing-deadline-assignee"
                                    className={controlClass}
                                    value={data.assignee_id}
                                    onChange={(e) => setData('assignee_id', e.target.value)}
                                    aria-invalid={errors.assignee_id ? true : undefined}
                                    aria-describedby={describedBy('hearing-deadline-assignee', errors.assignee_id)}
                                >
                                    <option value="">{hearingStrings.noResponsible}</option>
                                    {members.map((member) => (
                                        <option key={member.id} value={member.id}>
                                            {member.name}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                        </div>

                        <Field
                            id="hearing-deadline-soft-offset"
                            label={`${t.softOffset}*`}
                            error={errors.soft_offset_days}
                        >
                            <input
                                id="hearing-deadline-soft-offset"
                                type="number"
                                min={0}
                                max={30}
                                className={controlClass}
                                value={data.soft_offset_days}
                                onChange={(e) => setData('soft_offset_days', e.target.value)}
                                aria-invalid={errors.soft_offset_days ? true : undefined}
                                aria-describedby={describedBy('hearing-deadline-soft-offset', errors.soft_offset_days)}
                            />
                        </Field>

                        <section
                            aria-labelledby="hearing-deadline-preview-title"
                            aria-live="polite"
                            className="flex flex-col gap-2"
                        >
                            <h2 id="hearing-deadline-preview-title" className="text-sm font-semibold text-slate-800">
                                {t.preview}
                            </h2>
                            {!preview.ready && <p className="text-xs text-slate-600">{t.previewPending}</p>}
                            {preview.ready && 'error' in preview && (
                                <p className="text-xs text-red-700">{preview.error}</p>
                            )}
                            {preview.ready && 'calculation' in preview && (
                                <CalculationTrail calculation={preview.calculation} />
                            )}
                        </section>
                    </>
                )}

                <div className="flex justify-end gap-2 pt-2">
                    <button type="button" className={buttonClass.secondary} onClick={onClose}>
                        Cancelar
                    </button>
                    {rules.length > 0 && (
                        <button type="submit" className={buttonClass.primary} disabled={processing}>
                            {t.save}
                        </button>
                    )}
                </div>
            </form>
        </Modal>
    );
}
