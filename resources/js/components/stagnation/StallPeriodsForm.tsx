import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Reveal } from '@/components/motion';
import { Button, FormField, Input, Select } from '@/components/ui';

import { stagnationStrings } from '../../i18n/stagnation';
import { FormEnd } from '../law/cases/FormFromButton';
import type { StallPeriodsSection } from './CaseStallPeriods';

const t = stagnationStrings.stall;

type StallForm = {
    enforcement_kind: string;
    unsuccessful_attempt_known_on: string;
    prescription_years: string;
    plaintiff_pending_since: string;
};

interface FieldsProps {
    data: StallForm;
    errors: Partial<Record<keyof StallForm, string>>;
    setField: (field: keyof StallForm, value: string) => void;
    today: string;
}

/** Empty inputs become `null`; the enforcement-only fields are cleared when there is no enforcement. */
function payload(current: StallForm) {
    return {
        enforcement_kind: current.enforcement_kind || null,
        unsuccessful_attempt_known_on: current.enforcement_kind ? current.unsuccessful_attempt_known_on || null : null,
        prescription_years:
            current.enforcement_kind && current.prescription_years !== '' ? Number(current.prescription_years) : null,
        plaintiff_pending_since: current.plaintiff_pending_since || null,
    };
}

/** Only an enforcement (execução) has a suspension and an intercurrent prescription to count. */
function EnforcementFields({ data, errors, setField, today }: FieldsProps) {
    return (
        <Reveal className="grid gap-4 @2xl:grid-cols-2">
            <FormField
                id="unsuccessful_attempt_known_on"
                label={t.milestone}
                hint={t.milestoneHint}
                error={errors.unsuccessful_attempt_known_on}
            >
                <Input
                    type="date"
                    max={today}
                    value={data.unsuccessful_attempt_known_on}
                    onChange={(e) => setField('unsuccessful_attempt_known_on', e.target.value)}
                />
            </FormField>
            <FormField
                id="prescription_years"
                label={t.prescriptionYears}
                hint={t.prescriptionYearsHint}
                error={errors.prescription_years}
            >
                <Input
                    type="number"
                    min={1}
                    max={20}
                    inputMode="numeric"
                    value={data.prescription_years}
                    onChange={(e) => setField('prescription_years', e.target.value)}
                />
            </FormField>
        </Reveal>
    );
}

function StallFields(fields: FieldsProps) {
    const { data, errors, setField, today } = fields;
    return (
        <>
            <div className="grid gap-4 @2xl:grid-cols-2">
                <FormField id="enforcement_kind" label={t.enforcementKind} error={errors.enforcement_kind}>
                    <Select
                        value={data.enforcement_kind}
                        onChange={(e) => setField('enforcement_kind', e.target.value)}
                    >
                        <option value="">{t.enforcementNone}</option>
                        {Object.entries(t.enforcementKinds).map(([value, label]) => (
                            <option key={value} value={value}>
                                {label}
                            </option>
                        ))}
                    </Select>
                </FormField>
                <FormField
                    id="plaintiff_pending_since"
                    label={t.pendingSince}
                    hint={t.pendingSinceHint}
                    error={errors.plaintiff_pending_since}
                >
                    <Input
                        type="date"
                        max={today}
                        value={data.plaintiff_pending_since}
                        onChange={(e) => setField('plaintiff_pending_since', e.target.value)}
                    />
                </FormField>
            </div>
            {data.enforcement_kind !== '' && <EnforcementFields {...fields} />}
        </>
    );
}

type FormProps = { caseId: number; section: StallPeriodsSection; onDone: () => void };

function useStallForm({ caseId, section, onDone }: FormProps) {
    const form = useForm<StallForm>({
        enforcement_kind: section.enforcement_kind ?? '',
        unsuccessful_attempt_known_on: section.unsuccessful_attempt_known_on ?? '',
        prescription_years: section.prescription_years?.toString() ?? '',
        plaintiff_pending_since: section.plaintiff_pending_since ?? '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform(payload);
        form.put(`/erp/juridico/cases/${caseId}/prazos-legais-paralisacao`, {
            preserveScroll: true,
            onSuccess: onDone,
        });
    };
    return { form, submit };
}

/** Enforcement milestone, prescription years and "pending on the plaintiff since" for the case (#106). */
export default function StallPeriodsForm(props: FormProps) {
    const { form, submit } = useStallForm(props);
    const { data, setData, errors, processing } = form;
    return (
        <form onSubmit={submit} className="@container space-y-4" noValidate>
            <StallFields
                data={data}
                errors={errors}
                setField={(field, value) => setData(field, value)}
                today={props.section.today}
            />
            <FormEnd onCancel={props.onDone}>
                <Button type="submit" size="sm" loading={processing} loadingLabel="Salvando…">
                    {t.save}
                </Button>
            </FormEnd>
        </form>
    );
}
