import type { ReactNode } from 'react';

import { FormField, Input, Select } from '../ui';
import { courtArticles } from './courtArticles';
import type { CalculationPreview } from './useCalculationPreview';
import CalculationTrail from './CalculationTrail';
import { choiceClass, InlineError } from './surface';

/** Fields shared by "Novo prazo" and "Gerar prazo a partir desta publicação". */

export const UNITS: Record<string, { value: string; label: string }[]> = {
    procedural: [{ value: 'business_days', label: 'Dias úteis' }],
    criminal: [{ value: 'days', label: 'Dias corridos' }],
    substantive: [
        { value: 'days', label: 'Dias corridos' },
        { value: 'months', label: 'Meses' },
        { value: 'years', label: 'Anos' },
    ],
};

const NOT_DOUBLED = { value: '', label: 'Sem prazo em dobro' };

/** Who has doubled time in each kind. In criminal procedure only the public defender does; none in the others. */
export const DOUBLING: Record<string, { value: string; label: string }[]> = {
    procedural: [
        NOT_DOUBLED,
        { value: 'public_prosecutor', label: 'Ministério Público (Art. 180 CPC)' },
        { value: 'public_treasury', label: 'Fazenda Pública (Art. 183 CPC)' },
        { value: 'public_defender', label: 'Defensoria Pública (Art. 186 CPC)' },
        { value: 'co_parties_distinct_counsel', label: 'Litisconsortes com procuradores distintos (Art. 229 CPC)' },
    ],
    criminal: [NOT_DOUBLED, { value: 'public_defender', label: 'Defensoria Pública (LC 80/1994)' }],
};

function kindOptions(court: string | null | undefined) {
    const article = courtArticles(court)?.businessDays;
    return [
        { value: 'procedural', label: `Processual (dias úteis${article ? `, ${article}` : ''})` },
        { value: 'criminal', label: 'Processual penal (dias corridos, Art. 798 CPP)' },
        { value: 'substantive', label: 'Material (Art. 132 CC)' },
    ];
}

export const legendClass = 'block text-sm font-medium text-foreground';

export function KindRadios({
    kind,
    court,
    error,
    onChange,
}: {
    kind: string;
    /** The court chosen for the deadline, which names the article of the procedural option. */
    court?: string | null;
    error?: string;
    onChange: (kind: string) => void;
}) {
    return (
        <fieldset>
            <legend className={legendClass}>Tipo de prazo</legend>
            <div className="mt-2 flex flex-wrap gap-x-6 gap-y-3 text-sm text-foreground">
                {kindOptions(court).map((option) => (
                    <label key={option.value} className="flex items-center gap-2">
                        <input
                            type="radio"
                            name="kind"
                            value={option.value}
                            checked={kind === option.value}
                            onChange={() => onChange(option.value)}
                            aria-describedby={error ? 'kind-error' : undefined}
                            className={choiceClass}
                        />
                        {option.label}
                    </label>
                ))}
            </div>
            <InlineError id="kind-error" error={error} />
        </fieldset>
    );
}

type FieldErrors = Partial<Record<'length' | 'unit' | 'doubled_reason' | 'soft_offset_days', string>>;

export function LengthUnitFields({
    data,
    errors,
    required,
    onChange,
}: {
    data: { kind: string; length: string; unit: string };
    errors: FieldErrors;
    required?: boolean;
    onChange: (key: 'length' | 'unit', value: string) => void;
}) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField id="length" label="Duração" error={errors.length}>
                <Input
                    type="number"
                    min={1}
                    max={3650}
                    value={data.length}
                    onChange={(e) => onChange('length', e.target.value)}
                    required={required}
                />
            </FormField>
            <FormField id="unit" label="Unidade" error={errors.unit}>
                <Select
                    value={data.unit}
                    onChange={(e) => onChange('unit', e.target.value)}
                    options={UNITS[data.kind]}
                />
            </FormField>
        </div>
    );
}

export function DoublingField({
    kind,
    value,
    error,
    hint,
    onChange,
}: {
    kind: string;
    value: string;
    error?: string;
    hint?: string;
    onChange: (value: string) => void;
}) {
    return (
        <FormField id="doubled_reason" label="Prazo em dobro" error={error} hint={hint}>
            <Select value={value} onChange={(e) => onChange(e.target.value)} options={DOUBLING[kind]} />
        </FormField>
    );
}

export function SoftOffsetField({
    value,
    error,
    onChange,
}: {
    value: string;
    error?: string;
    onChange: (value: string) => void;
}) {
    return (
        <FormField id="soft_offset_days" label="Prazo interno" error={error} hint="Dias úteis antes do prazo fatal.">
            <Input type="number" min={0} max={30} value={value} onChange={(e) => onChange(e.target.value)} />
        </FormField>
    );
}

/** The live preview area: idle copy, an error, or the calculation trail. */
export function PreviewBody({ preview, idle }: { preview: CalculationPreview; idle: ReactNode }) {
    if (!preview.ready) {
        return <p className="text-sm text-foreground-muted">{idle}</p>;
    }
    if ('error' in preview) {
        return <p className="text-sm text-danger">{preview.error}</p>;
    }
    return <CalculationTrail calculation={preview.calculation} />;
}
