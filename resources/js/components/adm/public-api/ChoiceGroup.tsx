import { useId } from 'react';

import { Badge } from '../../ui';
import { checkClass, errorText } from '../AdmUi';

export interface Choice {
    key: string;
    label_pt: string;
    description_pt: string;
}

type Props = {
    legend: string;
    hint: string;
    emptyText: string;
    choices: Choice[];
    value: string[];
    onChange: (next: string[]) => void;
    error?: string;
    name: string;
};

/** Toggles `key` in `list`, keeping the server's option order stable. */
export function toggleKey(list: string[], key: string, choices: Choice[]): string[] {
    const next = list.includes(key) ? list.filter((k) => k !== key) : [...list, key];
    return choices.map((c) => c.key).filter((k) => next.includes(k));
}

/** Multi-checkbox fieldset for scopes and events: label, description and the raw key badge. */
export function ChoiceGroup({ legend, hint, emptyText, choices, value, onChange, error, name }: Props) {
    const id = useId();
    const describedBy = [error ? `${id}-error` : null, `${id}-hint`].filter(Boolean).join(' ');
    return (
        <fieldset aria-describedby={describedBy} aria-invalid={error ? true : undefined} className="space-y-2">
            <legend className="text-sm font-medium text-foreground">{legend}</legend>
            {error && (
                <p id={`${id}-error`} className={errorText}>
                    {error}
                </p>
            )}
            <p id={`${id}-hint`} className="text-sm text-foreground-muted">
                {choices.length === 0 ? emptyText : hint}
            </p>
            <ul className="grid gap-2 sm:grid-cols-2">
                {choices.map((choice) => (
                    <ChoiceItem
                        key={choice.key}
                        name={name}
                        choice={choice}
                        checked={value.includes(choice.key)}
                        onToggle={() => onChange(toggleKey(value, choice.key, choices))}
                    />
                ))}
            </ul>
        </fieldset>
    );
}

type ItemProps = { name: string; choice: Choice; checked: boolean; onToggle: () => void };

function ChoiceItem({ name, choice, checked, onToggle }: ItemProps) {
    const id = useId();
    return (
        <li className="rounded-control border border-border bg-surface p-3">
            <div className="flex items-start gap-3">
                <input
                    id={id}
                    type="checkbox"
                    name={name}
                    value={choice.key}
                    checked={checked}
                    onChange={onToggle}
                    aria-describedby={`${id}-description`}
                    className={`${checkClass} mt-0.5`}
                />
                <div className="min-w-0 space-y-1">
                    <label htmlFor={id} className="block text-sm font-medium text-foreground">
                        {choice.label_pt}
                    </label>
                    <p id={`${id}-description`} className="text-sm text-foreground-muted">
                        {choice.description_pt}
                    </p>
                    <Badge tone="neutral" className="font-mono">
                        {choice.key}
                    </Badge>
                </div>
            </div>
        </li>
    );
}
