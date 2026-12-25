import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { FormField, Input, Select } from '@/components/ui';

import { courtArticles } from '../deadlines/courtArticles';
import { doublingLabels, hearingStrings as t, triggerKindLabels } from '../../i18n/hearings';
import { AssigneePicker } from '../deadlines/AssigneePicker';
import { PreviewSection, ruleChooser, useDeadlinePreview } from './deadline-preview';
import { FormDialog, LabelSelectField } from './form-parts';
import type { DerivedRule, ExaminationView } from './types';

interface Props {
    examination: ExaminationView;
    rules: DerivedRule[];
    onClose: () => void;
}

type DerivedForm = {
    rule: string;
    title: string;
    trigger_kind: string;
    trigger_date: string;
    doubled_reason: string;
    court_ref: string;
    assignee_id: string;
    add_to_team: boolean;
    soft_offset_days: string;
};

type SetField = (field: Exclude<keyof DerivedForm, 'add_to_team'>, value: string) => void;
type Errors = Partial<Record<keyof DerivedForm, string>>;

const FORM_ID = 'derived-deadline-form';

function previewQuery(caseId: number, rule: DerivedRule | undefined, data: DerivedForm): string | null {
    if (!rule || data.trigger_date === '') return null;
    const params = new URLSearchParams({
        legal_case_id: String(caseId),
        kind: 'procedural',
        unit: 'business_days',
        length: String(rule.length),
        trigger_kind: data.trigger_kind,
        trigger_date: data.trigger_date,
        soft_offset_days: data.soft_offset_days === '' ? '0' : data.soft_offset_days,
    });
    if (data.doubled_reason !== '') params.set('doubled_reason', data.doubled_reason);
    if (data.court_ref !== '') params.set('court_ref', data.court_ref);
    return params.toString();
}

function initialData(examination: ExaminationView, first: DerivedRule | undefined): DerivedForm {
    return {
        rule: first?.code ?? '',
        title: first?.title ?? '',
        trigger_kind: 'availability',
        trigger_date: '',
        doubled_reason: '',
        court_ref: '',
        assignee_id: examination.responsible_user_id ? String(examination.responsible_user_id) : '',
        add_to_team: false,
        soft_offset_days: '2',
    };
}

interface RuleProps {
    rules: DerivedRule[];
    rule: DerivedRule | undefined;
    value: string;
    error?: string;
    /** The court typed in the form, or else the case's CNJ number. */
    court: string | null;
    onChoose: (code: string) => void;
}

function RuleField({ rules, rule, value, error, court, onChoose }: RuleProps) {
    return (
        <>
            <FormField id="derived-rule" label={`${t.derived.rule}*`} error={error}>
                <Select value={value} onChange={(e) => onChoose(e.target.value)} data-autofocus>
                    {rules.map((r) => (
                        <option key={r.code} value={r.code}>
                            {r.legal_basis} — {r.title}
                        </option>
                    ))}
                </Select>
            </FormField>
            {rule && (
                <p className="rounded-control bg-surface-subtle p-2 text-xs text-foreground">
                    {t.derived.length(rule.length, courtArticles(court)?.businessDays)} · {rule.legal_basis}
                </p>
            )}
        </>
    );
}

function TriggerFields({ data, errors, setField, hint }: FieldsProps & { hint?: string }) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <LabelSelectField
                id="derived-trigger-kind"
                label={`${t.derived.triggerKind}*`}
                labels={triggerKindLabels}
                value={data.trigger_kind}
                onChange={(value) => setField('trigger_kind', value)}
                error={errors.trigger_kind}
            />
            <FormField
                id="derived-trigger-date"
                label={`${t.derived.triggerDate}*`}
                error={errors.trigger_date}
                hint={hint}
            >
                <Input
                    type="date"
                    value={data.trigger_date}
                    onChange={(e) => setField('trigger_date', e.target.value)}
                    required
                />
            </FormField>
        </div>
    );
}

interface FieldsProps {
    data: DerivedForm;
    errors: Errors;
    setField: SetField;
}

function TitleField({ data, errors, setField }: FieldsProps) {
    return (
        <FormField id="derived-title" label={`${t.derived.deadlineTitle}*`} error={errors.title}>
            <Input value={data.title} onChange={(e) => setField('title', e.target.value)} maxLength={200} />
        </FormField>
    );
}

function CourtFields({ data, errors, setField }: FieldsProps) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <LabelSelectField
                id="derived-doubled"
                label={t.derived.doubled}
                labels={doublingLabels}
                value={data.doubled_reason}
                onChange={(value) => setField('doubled_reason', value)}
                error={errors.doubled_reason}
            />
            <FormField
                id="derived-court"
                label={t.derived.courtRef}
                error={errors.court_ref}
                hint={t.derived.courtHint}
            >
                <Input value={data.court_ref} onChange={(e) => setField('court_ref', e.target.value)} maxLength={40} />
            </FormField>
        </div>
    );
}

type AssigneeFieldsProps = FieldsProps & {
    caseId: number;
    chooseAssignee: (id: string, addToTeam: boolean) => void;
};

function AssigneeFields({ caseId, data, errors, setField, chooseAssignee }: AssigneeFieldsProps) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <AssigneePicker
                id="derived-assignee"
                label={t.derived.assignee}
                caseId={caseId}
                value={data.assignee_id}
                addToTeam={data.add_to_team}
                onChange={chooseAssignee}
                error={errors.assignee_id}
            />
            <FormField id="derived-soft-offset" label={`${t.derived.softOffset}*`} error={errors.soft_offset_days}>
                <Input
                    type="number"
                    min={0}
                    max={30}
                    value={data.soft_offset_days}
                    onChange={(e) => setField('soft_offset_days', e.target.value)}
                />
            </FormField>
        </div>
    );
}

/**
 * Creates a deadline derived from an expert examination (Art. 465 §1º or Art. 477 §1º CPC). The rule fixes the
 * length and citation; the user confirms the trigger; the server's deadline engine computes every date.
 */
export default function DerivedDeadlineDialog({ examination, rules, onClose }: Props) {
    const form = useForm<DerivedForm>(initialData(examination, rules[0]));
    const { data, setData, errors, processing } = form;
    const rule = rules.find((r) => r.code === data.rule) ?? rules[0];
    const chooseRule = ruleChooser<DerivedForm>(rules, setData);
    const ruleProps = { rules, rule, value: data.rule, error: errors.rule, onChoose: chooseRule };
    const preview = useDeadlinePreview(previewQuery(examination.legal_case_id, rule, data));
    const chooseAssignee = (assignee_id: string, add_to_team: boolean) =>
        setData((current) => ({ ...current, assignee_id, add_to_team }));
    const fields: FieldsProps = { data, errors, setField: (field, value) => setData(field, value) };

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/erp/juridico/pericias/${examination.id}/prazos`, { preserveScroll: true, onSuccess: onClose });
    };

    return (
        <FormDialog
            formId={FORM_ID}
            title={t.derived.title}
            onSubmit={submit}
            onClose={onClose}
            processing={processing}
            submitLabel={t.derived.save}
        >
            <RuleField {...ruleProps} court={data.court_ref || examination.case_number} />
            <TitleField {...fields} />
            <TriggerFields {...fields} hint={rule ? t.derived.triggerHint(rule.trigger_event) : undefined} />
            <CourtFields {...fields} />
            <AssigneeFields {...fields} caseId={examination.legal_case_id} chooseAssignee={chooseAssignee} />
            <PreviewSection
                id="derived-preview-title"
                title={t.derived.preview}
                pending={t.derived.previewPending}
                preview={preview}
            />
        </FormDialog>
    );
}
