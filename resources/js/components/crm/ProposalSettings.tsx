import type { FormEvent, ReactNode } from 'react';
import { useState } from 'react';
import { practiceAreas } from '../../i18n/crm';
import { proposalText as text } from '../../i18n/proposals';
import { buttonClass, Field, fieldClass, linkClass, panelClass, primaryClass } from './ProposalFields';

export const settingsHeading = 'font-serif text-xl leading-tight text-foreground';

export function AreaField({ value, onChange }: { value: string | null; onChange: (value: string | null) => void }) {
    return (
        <Field label={text.area}>
            <select value={value ?? ''} className={fieldClass} onChange={(e) => onChange(e.target.value || null)}>
                <option value="">{text.allAreas}</option>
                {Object.entries(practiceAreas).map(([key, label]) => (
                    <option key={key} value={key}>
                        {label}
                    </option>
                ))}
            </select>
        </Field>
    );
}

type UfProps = { label: string; states: string[]; value: string; onChange: (state: string) => void };

export function UfField({ label, states, value, onChange }: UfProps) {
    return (
        <Field label={label}>
            <select required className={fieldClass} value={value} onChange={(e) => onChange(e.target.value)}>
                <option value="">{text.choose}</option>
                {states.map((state) => (
                    <option key={state}>{state}</option>
                ))}
            </select>
        </Field>
    );
}

export type SettingsEntry = { id: number; title: string; detail: ReactNode; changeLabel: string };

/** Saved entries (fee-table rows or templates), each with a "change" action that loads it in the form. */
export function SettingsList(props: {
    title: string;
    empty: string;
    entries: SettingsEntry[];
    onSelect: (id: number) => void;
}) {
    return (
        <section className={panelClass}>
            <h2 className={settingsHeading}>{props.title}</h2>
            {props.entries.length ? (
                <ul className="divide-y divide-border">
                    {props.entries.map((entry) => (
                        <li key={entry.id} className="space-y-1 py-3">
                            <h3 className="font-semibold [overflow-wrap:anywhere]">{entry.title}</h3>
                            <p className="text-sm text-foreground-muted">{entry.detail}</p>
                            <button
                                type="button"
                                className={linkClass}
                                aria-label={entry.changeLabel}
                                onClick={() => props.onSelect(entry.id)}
                            >
                                {text.change}
                            </button>
                        </li>
                    ))}
                </ul>
            ) : (
                <p className="text-sm text-foreground-muted">{props.empty}</p>
            )}
        </section>
    );
}

type SubmittableForm = {
    processing: boolean;
    reset: () => void;
    submit: (
        method: 'patch' | 'post',
        url: string,
        options: { preserveScroll: boolean; onSuccess: () => void },
    ) => void;
    delete: (url: string, options: { preserveScroll: boolean; onSuccess: () => void }) => void;
};

/** Save (create or update), remove with confirmation, and a key that remounts uncontrolled decimal inputs. */
export function useSettingsSubmit(form: SubmittableForm, href: string, editing: boolean, onDone: () => void) {
    const [reset, setReset] = useState(0);
    function save(e: FormEvent<HTMLFormElement>) {
        e.preventDefault();
        form.submit(editing ? 'patch' : 'post', href, {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                setReset((value) => value + 1);
                onDone();
            },
        });
    }
    function remove() {
        if (window.confirm(text.confirmRemoval)) form.delete(href, { preserveScroll: true, onSuccess: onDone });
    }
    return { reset, save, remove };
}

export function SettingsActions(props: {
    editing: boolean;
    processing: boolean;
    onCancel: () => void;
    onRemove: () => void;
}) {
    return (
        <div className="flex flex-wrap gap-2">
            <button type="submit" className={primaryClass} disabled={props.processing}>
                {text.saveSettings}
            </button>
            {props.editing && (
                <>
                    <button type="button" className={buttonClass} disabled={props.processing} onClick={props.onCancel}>
                        {text.cancel}
                    </button>
                    <button type="button" className={buttonClass} disabled={props.processing} onClick={props.onRemove}>
                        {text.remove}
                    </button>
                </>
            )}
        </div>
    );
}
