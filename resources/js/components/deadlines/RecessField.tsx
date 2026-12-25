import { FormField, Select } from '../ui';
import type { CalculationPreview } from './useCalculationPreview';

/** The answers about CPP Art. 798-A (`RecessRule`): the suspension from 20/12 to 20/01 and its three exceptions. */
export const RECESS_ANSWERS = [
    { value: 'suspended', label: 'Não, o prazo fica suspenso' },
    { value: 'custody', label: 'Sim, réu preso em processo vinculado à prisão' },
    { value: 'maria_da_penha', label: 'Sim, Lei Maria da Penha' },
    { value: 'urgent', label: 'Sim, medida urgente com despacho fundamentado' },
];

/** The question matters once the count meets those days; an answer already given stays in sight. */
export function asksRecess(data: { kind: string; recess_rule: string }, preview: CalculationPreview, error?: string) {
    if (data.kind !== 'criminal') return false;
    if (data.recess_rule !== '' || error) return true;
    return (
        preview.ready &&
        'calculation' in preview &&
        preview.calculation.warnings.some(({ code }) => code === 'criminal_recess_unanswered')
    );
}

export function RecessField({
    value,
    error,
    className,
    onChange,
}: {
    value: string;
    error?: string;
    className?: string;
    onChange: (value: string) => void;
}) {
    return (
        <FormField
            id="recess_rule"
            label="Alguma exceção à suspensão de 20/12 a 20/01?"
            hint="Art. 798-A CPP. Sem resposta, a prévia mostra a data mais cedo."
            error={error}
            required
            className={className}
        >
            <Select
                value={value}
                onChange={(e) => onChange(e.target.value)}
                placeholder="Selecione…"
                className="truncate"
                options={RECESS_ANSWERS}
            />
        </FormField>
    );
}
