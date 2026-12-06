import { useId } from 'react';
import { leadDistribution, practiceAreas } from '../../i18n/crm';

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
            <label htmlFor={id} className="block text-sm font-medium">
                {leadDistribution.subjectArea}
            </label>
            <select
                id={id}
                name="practice_area"
                value={value}
                onChange={(event) => onChange(event.target.value)}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? errorId : undefined}
                className="w-full rounded-md border border-slate-500 bg-white px-3 py-2 text-sm text-slate-900"
            >
                <option value="outro">{leadDistribution.unknownArea}</option>
                {Object.entries(practiceAreas)
                    .filter(([area]) => area !== 'outro')
                    .map(([area, label]) => (
                        <option key={area} value={area}>
                            {label}
                        </option>
                    ))}
            </select>
            {error && (
                <p id={errorId} className="text-sm">
                    {error}
                </p>
            )}
        </div>
    );
}
