import { useForm } from '@inertiajs/react';

import { FormField, Input, Textarea } from '@/components/ui';

import { hearingModeLabels, hearingStatusLabels, hearingStrings as t, hearingTypeLabels } from '../../i18n/hearings';
import { CaseSelectField, FormDialog, LabelSelectField, MemberSelectField, useCrudHandlers } from './form-parts';
import type { CaseOption, HearingView, MemberOption } from './types';

interface Props {
    hearing: HearingView | null;
    /** Fixed case (dossier) or `null` to let the user pick one from `cases`. */
    caseId: number | null;
    cases?: CaseOption[];
    members: MemberOption[];
    onClose: () => void;
}

type HearingForm = {
    legal_case_id: string;
    hearing_type: string;
    starts_at: string;
    ends_at: string;
    mode: string;
    location: string;
    link: string;
    status: string;
    responsible_user_id: string;
    outcome_notes: string;
};

interface FieldsProps {
    data: HearingForm;
    errors: Partial<Record<keyof HearingForm, string>>;
    setField: (field: keyof HearingForm, value: string) => void;
}

const FORM_ID = 'hearing-dialog-form';

function initialData(hearing: HearingView | null, caseId: number | null): HearingForm {
    return {
        legal_case_id: String(hearing?.legal_case_id ?? caseId ?? ''),
        hearing_type: hearing?.hearing_type ?? 'conciliation',
        starts_at: hearing?.starts_local ?? '',
        ends_at: hearing?.ends_local ?? '',
        mode: hearing?.mode ?? 'virtual',
        location: hearing?.location ?? '',
        link: hearing?.link ?? '',
        status: hearing?.status ?? 'scheduled',
        responsible_user_id: hearing?.responsible_user_id ? String(hearing.responsible_user_id) : '',
        outcome_notes: hearing?.outcome_notes ?? '',
    };
}

function TypeStatusFields({ data, errors, setField }: FieldsProps) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <LabelSelectField
                id="hearing-type"
                label={`${t.fields.hearingType}*`}
                labels={hearingTypeLabels}
                value={data.hearing_type}
                onChange={(value) => setField('hearing_type', value)}
                error={errors.hearing_type}
                autoFocus
            />
            <LabelSelectField
                id="hearing-status"
                label={`${t.fields.status}*`}
                labels={hearingStatusLabels}
                value={data.status}
                onChange={(value) => setField('status', value)}
                error={errors.status}
            />
        </div>
    );
}

function WhenFields({ data, errors, setField }: FieldsProps) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField
                id="hearing-starts-at"
                label={`${t.fields.startsAt}*`}
                error={errors.starts_at}
                hint={t.timezoneHint}
            >
                <Input
                    type="datetime-local"
                    value={data.starts_at}
                    onChange={(e) => setField('starts_at', e.target.value)}
                    required
                />
            </FormField>
            <FormField id="hearing-ends-at" label={t.fields.endsAt} error={errors.ends_at}>
                <Input
                    type="datetime-local"
                    value={data.ends_at}
                    onChange={(e) => setField('ends_at', e.target.value)}
                />
            </FormField>
        </div>
    );
}

function WhereFields({ data, errors, setField }: FieldsProps) {
    return (
        <>
            <LabelSelectField
                id="hearing-mode"
                label={`${t.fields.mode}*`}
                labels={hearingModeLabels}
                value={data.mode}
                onChange={(value) => setField('mode', value)}
                error={errors.mode}
                hint={t.fields.modeHint}
            />
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField id="hearing-location" label={t.fields.location} error={errors.location}>
                    <Input
                        value={data.location}
                        onChange={(e) => setField('location', e.target.value)}
                        maxLength={500}
                    />
                </FormField>
                <FormField id="hearing-link" label={t.fields.link} error={errors.link}>
                    <Input
                        type="url"
                        value={data.link}
                        onChange={(e) => setField('link', e.target.value)}
                        maxLength={500}
                    />
                </FormField>
            </div>
        </>
    );
}

function OutcomeFields({ data, errors, setField, members }: FieldsProps & { members: MemberOption[] }) {
    return (
        <>
            <MemberSelectField
                id="hearing-responsible"
                label={t.fields.responsible}
                members={members}
                value={data.responsible_user_id}
                onChange={(value) => setField('responsible_user_id', value)}
                error={errors.responsible_user_id}
            />
            <FormField id="hearing-outcome" label={t.fields.outcomeNotes} error={errors.outcome_notes}>
                <Textarea
                    rows={3}
                    value={data.outcome_notes}
                    onChange={(e) => setField('outcome_notes', e.target.value)}
                />
            </FormField>
        </>
    );
}

/** Create (`hearing === null`) or edit a hearing. Times are São Paulo wall-clock times. */
export default function HearingDialog({ hearing, caseId, cases = [], members, onClose }: Props) {
    const form = useForm<HearingForm>(initialData(hearing, caseId));
    const { data, setData, errors, processing } = form;
    const fields: FieldsProps = { data, errors, setField: (field, value) => setData(field, value) };

    const { submit, destroy } = useCrudHandlers(
        form,
        '/erp/juridico/audiencias',
        hearing?.id ?? null,
        t.confirmDeleteHearing,
        onClose,
    );

    return (
        <FormDialog
            formId={FORM_ID}
            title={hearing ? t.editHearing : t.newHearing}
            onSubmit={submit}
            onClose={onClose}
            processing={processing}
            onDelete={destroy}
        >
            {caseId === null && (
                <CaseSelectField
                    id="hearing-case"
                    label={t.fields.case}
                    cases={cases}
                    value={data.legal_case_id}
                    onChange={(value) => setData('legal_case_id', value)}
                    error={errors.legal_case_id}
                />
            )}
            <TypeStatusFields {...fields} />
            <WhenFields {...fields} />
            <WhereFields {...fields} />
            <OutcomeFields {...fields} members={members} />
        </FormDialog>
    );
}
