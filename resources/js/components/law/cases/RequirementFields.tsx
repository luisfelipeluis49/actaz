import { FormField, Input, Select } from '@/components/ui';

import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import { hintFor } from '../../../i18n/unreadable';
import type { CaseContactOption, ExpectedKindOption } from '../CaseDocumentRequirements';

export type RequirementData = { label: string; expected_kind: string; max_age_days: string; contact_id: string };

/** Body sent to the server: the age limit and contact become numbers (an empty age is `null`). */
export function requirementPayload(data: RequirementData) {
    return {
        label: data.label,
        expected_kind: data.expected_kind,
        max_age_days: data.max_age_days ? Number(data.max_age_days) : null,
        contact_id: data.contact_id ? Number(data.contact_id) : null,
    };
}

interface Props {
    /** Prefix for the control ids (`doc-req` for the new requirement). */
    idPrefix: string;
    data: RequirementData;
    errors: Partial<Record<keyof RequirementData, string>>;
    setField: (field: keyof RequirementData, value: string) => void;
    expectedKinds: ExpectedKindOption[];
    contacts: CaseContactOption[];
    /** The stored name cannot be read: the field starts empty and may stay so. */
    labelLost?: boolean;
}

/** Label, expected kind, maximum age and holder of a required document (add and edit forms). */
export default function RequirementFields(props: Props) {
    const { idPrefix, data, errors, setField, expectedKinds, contacts, labelLost } = props;
    return (
        <div className="grid items-start gap-4 sm:grid-cols-2">
            <FormField id={`${idPrefix}-label`} label={t.labelField} hint={hintFor(labelLost)} error={errors.label}>
                <Input
                    required={!labelLost}
                    placeholder={t.labelPlaceholder}
                    value={data.label}
                    onChange={(e) => setField('label', e.target.value)}
                />
            </FormField>
            <FormField id={`${idPrefix}-kind`} label={t.kindField} error={errors.expected_kind}>
                <Select
                    value={data.expected_kind}
                    onChange={(e) => setField('expected_kind', e.target.value)}
                    options={expectedKinds}
                />
            </FormField>
            <FormField id={`${idPrefix}-contact`} label={t.contactField} error={errors.contact_id}>
                <Select
                    value={data.contact_id}
                    onChange={(e) => setField('contact_id', e.target.value)}
                    placeholder="Selecione…"
                    options={contacts.map((c) => ({ value: String(c.id), label: c.name }))}
                />
            </FormField>
            <FormField id={`${idPrefix}-age`} label={t.maxAgeField} error={errors.max_age_days}>
                <Input
                    type="number"
                    min={1}
                    placeholder={t.maxAgePlaceholder}
                    value={data.max_age_days}
                    onChange={(e) => setField('max_age_days', e.target.value)}
                />
            </FormField>
        </div>
    );
}
