import { proposalText as text } from '../../i18n/proposals';
import { Field, fieldClass, type Terms } from './ProposalBase';

type TermsProps = { terms: Terms; onChange: (terms: Terms) => void };

function ScopeFields({ terms, onChange }: TermsProps) {
    return (
        <>
            <Field label={text.scope}>
                <select
                    className={fieldClass}
                    value={terms.scope ?? ''}
                    onChange={(e) => onChange({ ...terms, scope: (e.target.value || null) as Terms['scope'] })}
                >
                    <option value="">{text.choose}</option>
                    <option value="all">{text.allInstances}</option>
                    <option value="specific">{text.specificInstance}</option>
                </select>
            </Field>
            {terms.scope === 'specific' && (
                <Field label={text.instance}>
                    <input
                        className={fieldClass}
                        maxLength={4000}
                        value={terms.instance}
                        onChange={(e) => onChange({ ...terms, instance: e.target.value })}
                    />
                </Field>
            )}
        </>
    );
}

function ValidityField({ terms, onChange }: TermsProps) {
    return (
        <Field label={text.validity}>
            <input
                className={fieldClass}
                type="number"
                min="1"
                max="3650"
                step="1"
                value={terms.validity_days ?? ''}
                onChange={(e) =>
                    onChange({ ...terms, validity_days: e.target.value === '' ? null : Number(e.target.value) })
                }
            />
        </Field>
    );
}

const yesNoKeys = [
    ['expenses_included', text.expenses],
    ['court_costs_included', text.courtCosts],
] as const;

function YesNoFields({ terms, onChange }: TermsProps) {
    return yesNoKeys.map(([key, label]) => (
        <Field key={key} label={label}>
            <select
                className={fieldClass}
                value={terms[key] === null ? '' : String(terms[key])}
                onChange={(e) =>
                    onChange({ ...terms, [key]: e.target.value === '' ? null : e.target.value === 'true' })
                }
            >
                <option value="">{text.choose}</option>
                <option value="true">{text.yes}</option>
                <option value="false">{text.no}</option>
            </select>
        </Field>
    ));
}

const clauses = [
    ['payment', text.payment],
    ['settlement', text.settlement],
    ['sucumbencia', text.sucumbencia],
    ['adjustment_termination', text.adjustment],
] as const;

export function ClauseFields({ terms, onChange }: TermsProps) {
    return (
        <fieldset className="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2">
            <legend className="mb-3 font-semibold text-foreground">{text.terms}</legend>
            <div className="sm:col-span-2">
                <Field label={text.object}>
                    <textarea
                        className={fieldClass}
                        maxLength={4000}
                        value={terms.object}
                        onChange={(e) => onChange({ ...terms, object: e.target.value })}
                    />
                </Field>
            </div>
            <ScopeFields terms={terms} onChange={onChange} />
            <ValidityField terms={terms} onChange={onChange} />
            <YesNoFields terms={terms} onChange={onChange} />
            {clauses.map(([key, label]) => (
                <Field key={key} label={label}>
                    <textarea
                        className={fieldClass}
                        rows={3}
                        maxLength={4000}
                        value={terms[key]}
                        onChange={(e) => onChange({ ...terms, [key]: e.target.value })}
                    />
                </Field>
            ))}
        </fieldset>
    );
}
