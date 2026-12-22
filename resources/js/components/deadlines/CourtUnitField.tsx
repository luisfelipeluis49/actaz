import { courtUnitStrings } from '../../i18n/publications';
import { FormField, Select } from '../ui';

/** The court of the case (`8.26`) and only its units (`8.26/12`), as the server offers them (#430). */
export interface CourtUnits {
    court: string | null;
    units: { code: string; label: string }[];
}

/** "Comarca ou unidade": the empty choice means none, and then city holidays are not counted. */
export function CourtUnitField({
    value,
    units,
    hint = courtUnitStrings.hint,
    error,
    onChange,
}: {
    value: string;
    units: CourtUnits['units'];
    hint?: string;
    error?: string;
    onChange: (value: string) => void;
}) {
    return (
        <FormField id="court_ref" label={courtUnitStrings.label} hint={hint} error={error}>
            <Select
                value={value}
                onChange={(e) => onChange(e.target.value)}
                placeholder={courtUnitStrings.none}
                className="truncate"
                options={units.map((unit) => ({ value: unit.code, label: unit.label }))}
            />
        </FormField>
    );
}
