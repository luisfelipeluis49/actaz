import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, FormField, Input, Select, useConfirm } from '@/components/ui';

import { stagnationStrings } from '../../i18n/stagnation';

const t = stagnationStrings.rules;

export interface RuleRow {
    id: number;
    practice_area: string | null;
    label: string;
    days: number;
}

export type AreaOption = { value: string; label: string };

const ruleUrl = '/erp/juridico/processos-parados/regras';

function useRuleEditor(rule: RuleRow) {
    const form = useForm({ days: String(rule.days) });
    const confirm = useConfirm();
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`${ruleUrl}/${rule.id}`, { preserveScroll: true });
    };
    const destroy = async () => {
        if (await confirm({ title: t.confirmRemove, confirmLabel: t.remove, tone: 'danger' })) {
            router.delete(`${ruleUrl}/${rule.id}`, { preserveScroll: true });
        }
    };
    return { form, submit, destroy };
}

/** Edits or removes one stagnation threshold (firm default or a practice-area override). */
export function RuleEditor({ rule }: { rule: RuleRow }) {
    const { form, submit, destroy } = useRuleEditor(rule);
    const { data, setData, errors, processing } = form;

    return (
        <li className="rounded-card border border-border bg-surface p-4 shadow-elev-1">
            <form onSubmit={submit} noValidate className="flex flex-wrap items-end gap-3">
                <FormField
                    id={`stagnation-rule-${rule.id}`}
                    label={`${rule.label} — ${t.days}`}
                    error={errors.days}
                    className="min-w-56 grow"
                >
                    <Input
                        type="number"
                        inputMode="numeric"
                        min={7}
                        max={730}
                        value={data.days}
                        onChange={(e) => setData('days', e.target.value)}
                        required
                    />
                </FormField>
                <Button type="submit" disabled={processing}>
                    {t.save}
                    <span className="sr-only">: {rule.label}</span>
                </Button>
                <Button variant="danger" onClick={destroy}>
                    {t.remove}
                    <span className="sr-only">: {rule.label}</span>
                </Button>
            </form>
        </li>
    );
}

/** Adds the firm default or an area override; remounted (fresh defaults) whenever the rule list changes. */
export function NewRuleForm({ hasDefault, available }: { hasDefault: boolean; available: AreaOption[] }) {
    const form = useForm({ practice_area: hasDefault ? (available[0]?.value ?? '') : '', days: '60' });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(ruleUrl, { preserveScroll: true });
    };

    return (
        <form
            onSubmit={submit}
            noValidate
            className="flex flex-wrap items-end gap-3 rounded-card border border-border bg-surface p-4 shadow-elev-1"
        >
            <FormField id="stagnation-new-area" label={t.area} error={errors.practice_area} className="min-w-56 grow">
                <Select
                    value={data.practice_area}
                    onChange={(e) => setData('practice_area', e.target.value)}
                    placeholder={hasDefault ? undefined : t.defaultArea}
                    options={available}
                />
            </FormField>
            <FormField id="stagnation-new-days" label={t.days} error={errors.days} className="w-48">
                <Input
                    type="number"
                    inputMode="numeric"
                    min={7}
                    max={730}
                    value={data.days}
                    onChange={(e) => setData('days', e.target.value)}
                    required
                />
            </FormField>
            <Button type="submit" disabled={processing}>
                {t.create}
            </Button>
        </form>
    );
}
