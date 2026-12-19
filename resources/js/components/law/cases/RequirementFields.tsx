import { FormField, Input, Select } from '@/components/ui';

import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import type { CaseContactOption, ExpectedKindOption } from '../CaseDocumentRequirements';

export type RequirementData = { label: string; expected_kind: string; max_age_days: string; contact_id: string };

/** Body sent to the server: the age limit and contact become numbers (an empty age is `null`). */
export function requirementPayload(data: RequirementData) {
    return {
        label: data.label,
        expected_kind: data.expected_kind,
        max_age_days: data.max_age_days ? Number(data.max_age_days) : null,
        contact_id: Number(data.contact_id),
    };
}

interface Props {
    /** Prefix for the control ids (`doc-req` for the new requirement). */
    idPrefix: string;
    data: RequirementData;
    setField: (field: keyof RequirementData, value: string) => void;
    expectedKinds: ExpectedKindOption[];
    contacts: CaseContactOption[];
    /** Placeholders are shown on the "new requirement" form only. */
    placeholders?: boolean;
}

/** Label, expected kind, maximum age and holder of a required document (add and edit forms). */
export default function RequirementFields({ idPrefix, data, setField, expectedKinds, contacts, placeholders }: Props) {
    return (
        <div className="grid gap-3 sm:grid-cols-2">
            <FormField id={`${idPrefix}-label`} label={t.labelField} className="sm:col-span-2">
                <Input
                    required
                    placeholder={placeholders ? t.labelPlaceholder : undefined}
                    value={data.label}
                    onChange={(e) => setField('label', e.target.value)}
                />
            </FormField>
            <FormField id={`${idPrefix}-kind`} label={t.kindField}>
                <Select
                    value={data.expected_kind}
                    onChange={(e) => setField('expected_kind', e.target.value)}
                    options={expectedKinds}
                />
            </FormField>
            <FormField id={`${idPrefix}-age`} label={t.maxAgeField}>
                <Input
                    type="number"
                    min={1}
                    placeholder={placeholders ? t.maxAgePlaceholder : undefined}
                    value={data.max_age_days}
                    onChange={(e) => setField('max_age_days', e.target.value)}
                />
            </FormField>
            <FormField id={`${idPrefix}-contact`} label={t.contactField} className="sm:col-span-2">
                <Select
                    value={data.contact_id}
                    onChange={(e) => setField('contact_id', e.target.value)}
                    options={contacts.map((c) => ({ value: String(c.id), label: c.name }))}
                />
            </FormField>
        </div>
    );
}
