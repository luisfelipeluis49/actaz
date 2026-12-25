import { useId } from 'react';

import {
    accessText as text,
    levelLabels,
    levelMeanings,
    type OpenLevel,
    whatsappLevelNote,
} from '../../../i18n/case-access';

const LEVELS: OpenLevel[] = ['normal', 'confidencial'];

function Level({ level, chosen, onChoose }: { level: OpenLevel; chosen: boolean; onChoose: () => void }) {
    const id = useId();
    return (
        <div className="flex items-start gap-2.5 text-sm text-foreground">
            <input
                id={id}
                type="radio"
                name="confidentiality_level"
                value={level}
                checked={chosen}
                onChange={onChoose}
                aria-describedby={`${id}-hint`}
                className="ax-focus-ring mt-0.5 size-4 shrink-0 accent-primary"
            />
            <div className="min-w-0">
                <label htmlFor={id} className="font-medium">
                    {levelLabels[level]}
                </label>
                <p id={`${id}-hint`} className="mt-0.5 text-[0.8125rem] text-foreground-muted">
                    {levelMeanings[level]}
                </p>
            </div>
        </div>
    );
}

/** The two levels of a case that is not sealed, each with what it means. */
export default function LevelChoice({
    value,
    onChange,
    error,
}: {
    value: OpenLevel;
    onChange: (level: OpenLevel) => void;
    error?: string;
}) {
    const id = useId();
    return (
        <fieldset className="space-y-3" aria-describedby={error ? `${id}-error` : undefined}>
            <legend className="mb-2 text-sm font-medium text-foreground">{text.level}</legend>
            {LEVELS.map((level) => (
                <Level key={level} level={level} chosen={value === level} onChoose={() => onChange(level)} />
            ))}
            <p className="text-[0.8125rem] text-foreground-muted">{whatsappLevelNote}</p>
            {error && (
                <p id={`${id}-error`} role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </fieldset>
    );
}
