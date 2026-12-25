import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { FormField, Input, Select } from '@/components/ui';

import { formatPlainDate } from '../agenda/dates';
import { courtArticles } from '../deadlines/courtArticles';
import { hearingStrings } from '../../i18n/hearings';
import { PreviewSection, ruleChooser, useDeadlinePreview } from './deadline-preview';
import { FormDialog, MemberSelectField } from './form-parts';
import type { HearingRule, HearingView, MemberOption } from './types';

const t = hearingStrings.backward;
const FORM_ID = 'hearing-deadline-form';

interface Props {
    hearing: HearingView;
    rules: HearingRule[];
    members: MemberOption[];
    onClose: () => void;
}

type BackwardForm = {
    rule: string;
    title: string;
    court_ref: string;
    assignee_id: string;
    soft_offset_days: string;
};

type SetField = (field: keyof BackwardForm, value: string) => void;

function previewQuery(hearing: HearingView, rule: HearingRule | undefined, data: BackwardForm): string | null {
    if (!rule) return null;
    const params = new URLSearchParams({
        legal_case_id: String(hearing.legal_case_id),
        kind: 'procedural',
        unit: 'business_days',
        length: String(rule.length),
        trigger_kind: 'backward_from_event',
        trigger_date: hearing.date,
        soft_offset_days: data.soft_offset_days === '' ? '0' : data.soft_offset_days,
    });
    if (data.court_ref !== '') params.set('court_ref', data.court_ref);
    return params.toString();
}

interface FieldsProps {
    hearing: HearingView;
    rules: HearingRule[];
    rule: HearingRule | undefined;
    members: MemberOption[];
    data: BackwardForm;
    errors: Partial<Record<keyof BackwardForm, string>>;
    setField: SetField;
    chooseRule: (code: string) => void;
}

function RuleFields({ hearing, rules, rule, data, errors, setField, chooseRule }: FieldsProps) {
    return (
        <>
            <FormField id="hearing-deadline-rule" label={`${t.rule}*`} error={errors.rule}>
                <Select value={data.rule} onChange={(e) => chooseRule(e.target.value)} data-autofocus>
                    {rules.map((r) => (
                        <option key={r.code} value={r.code}>
                            {r.legal_basis} — {r.title}
                        </option>
                    ))}
                </Select>
            </FormField>
            {rule && (
                <p className="rounded-control bg-surface-subtle p-2 text-xs text-foreground">
                    {t.length(rule.length)} ({formatPlainDate(hearing.date)}) · {rule.legal_basis} ·{' '}
                    {t.actor(rule.actor)}
                </p>
            )}
            <FormField id="hearing-deadline-name" label={`${t.deadlineTitle}*`} error={errors.title}>
                <Input
                    value={data.title}
                    onChange={(e) => setField('title', e.target.value)}
                    maxLength={200}
                    required
                />
            </FormField>
        </>
    );
}

function DetailFields({ members, data, errors, setField }: FieldsProps) {
    return (
        <>
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField id="hearing-deadline-court" label={t.courtRef} error={errors.court_ref} hint={t.courtHint}>
                    <Input
                        value={data.court_ref}
                        onChange={(e) => setField('court_ref', e.target.value)}
                        maxLength={40}
                    />
                </FormField>
                <MemberSelectField
                    id="hearing-deadline-assignee"
                    label={t.assignee}
                    members={members}
                    value={data.assignee_id}
                    onChange={(value) => setField('assignee_id', value)}
                    error={errors.assignee_id}
                />
            </div>
            <FormField id="hearing-deadline-soft-offset" label={`${t.softOffset}*`} error={errors.soft_offset_days}>
                <Input
                    type="number"
                    min={0}
                    max={30}
                    value={data.soft_offset_days}
                    onChange={(e) => setField('soft_offset_days', e.target.value)}
                />
            </FormField>
        </>
    );
}

function Intro({ court }: { court: string | null }) {
    return <p className="text-sm text-foreground">{t.intro(courtArticles(court)?.recess)}</p>;
}

function useBackwardForm(hearing: HearingView, rules: HearingRule[]) {
    const first = rules[0];
    const form = useForm<BackwardForm>({
        rule: first?.code ?? '',
        title: first?.title ?? '',
        court_ref: '',
        assignee_id: hearing.responsible_user_id ? String(hearing.responsible_user_id) : '',
        soft_offset_days: '2',
    });
    const rule = rules.find((r) => r.code === form.data.rule) ?? first;
    return { form, rule, chooseRule: ruleChooser<BackwardForm>(rules, form.setData) };
}

/**
 * Creates a deadline counted back from a hearing (Arts. 334 §5º, 455 §1º and 477 caput and §4º CPC; #103). The rule
 * fixes the length and citation, the hearing gives the event date, and the server's deadline engine computes every
 * date; the preview uses the hearing's local day (the server recomputes it in the court's time zone on save).
 */
export default function HearingDeadlineDialog({ hearing, rules, members, onClose }: Props) {
    const { form, rule, chooseRule } = useBackwardForm(hearing, rules);
    const { data, setData, errors, processing } = form;
    const preview = useDeadlinePreview(previewQuery(hearing, rule, data), false);
    const setField: SetField = (field, value) => setData(field, value);
    const fields = { hearing, rules, rule, members, data, errors, setField, chooseRule };

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/erp/juridico/audiencias/${hearing.id}/prazos`, { preserveScroll: true, onSuccess: onClose });
    };

    return (
        <FormDialog
            formId={FORM_ID}
            title={t.title}
            onSubmit={submit}
            onClose={onClose}
            processing={processing}
            submitLabel={t.save}
            hideSubmit={rules.length === 0}
        >
            <Intro court={data.court_ref || hearing.case_number} />
            {rules.length === 0 ? (
                <p className="text-sm text-foreground-muted">{t.noRules}</p>
            ) : (
                <>
                    <RuleFields {...fields} />
                    <DetailFields {...fields} />
                    <PreviewSection
                        id="hearing-deadline-preview-title"
                        title={t.preview}
                        pending={t.previewPending}
                        preview={preview}
                    />
                </>
            )}
        </FormDialog>
    );
}
