import { useId } from 'react';
import { leadDistribution, practiceAreas } from '../../i18n/crm';
import { crmField } from './Fields';

const areaOptions = Object.entries(practiceAreas).filter(([area]) => area !== 'outro');

export default function IntakePracticeArea({
    value,
    onChange,
    error,
}: {
    value: string;
    onChange: (value: string) => void;
    error?: string;
}) {
    const id = useId();
    const errorId = `${id}-error`;
    return (
        <div className="space-y-1">
            <label htmlFor={id} className="block text-sm font-medium text-foreground">
                {leadDistribution.subjectArea}
            </label>
            <select
                id={id}
                name="practice_area"
                value={value}
                onChange={(event) => onChange(event.target.value)}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? errorId : undefined}
                className={crmField}
            >
                <option value="outro">{leadDistribution.unknownArea}</option>
                {areaOptions.map(([area, label]) => (
                    <option key={area} value={area}>
                        {label}
                    </option>
                ))}
            </select>
            {error && (
                <p id={errorId} className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}
