import { proposalText, termsText as text } from '../../../i18n/proposals';
import { Reveal } from '../../motion';
import { FormField, Input, Section, type SectionProps, Textarea } from '../../ui';
import { ChoiceField } from '../ChoiceField';
import { CountField } from './AmountField';
import { FeeFields, ReferenceFields } from './FeeFields';
import type { PricingOptions, Terms } from './types';

type PartProps = { terms: Terms; set: (changes: Partial<Terms>) => void };

const scopes = [
    { value: 'all', label: text.allInstances },
    { value: 'specific', label: text.specificInstance },
] as const;

function ScopeFields({ terms, set }: PartProps) {
    return (
        <>
            <ChoiceField
                id="terms-scope"
                name="scope"
                label={text.scope}
                required={false}
                value={terms.scope ?? ''}
                choices={[...scopes]}
                onChange={(scope) => set({ scope })}
                onClear={() => set({ scope: null })}
            />
            {terms.scope === 'specific' && (
                <Reveal>
                    <FormField id="terms-instance" label={text.instance}>
                        <Input
                            maxLength={4000}
                            value={terms.instance}
                            onChange={({ target }) => set({ instance: target.value })}
                        />
                    </FormField>
                </Reveal>
            )}
        </>
    );
}

function ObjectFields({ terms, set, strict }: PartProps & Pick<TermsFieldsProps, 'strict'>) {
    return (
        <div className="space-y-4">
            <FormField id="terms-object" label={proposalText.object} hint={text.objectHint}>
                <Textarea
                    rows={3}
                    maxLength={4000}
                    value={terms.object}
                    onChange={({ target }) => set({ object: target.value })}
                />
            </FormField>
            <ScopeFields {...{ terms, set }} />
            <div className="max-w-56">
                <CountField
                    id="terms-validity"
                    label={text.validity}
                    unit={text.validityUnit}
                    max={3650}
                    required={strict}
                    value={terms.validity_days}
                    onChange={(validity_days) => set({ validity_days })}
                />
            </div>
        </div>
    );
}

const yesNo = [
    { value: 'true', label: proposalText.yes },
    { value: 'false', label: proposalText.no },
] as const;

const asked = [
    ['expenses_included', proposalText.expenses, 'terms-expenses'],
    ['court_costs_included', proposalText.courtCosts, 'terms-court-costs'],
] as const;

function PaymentFields({ terms, set }: PartProps) {
    return (
        <div className="space-y-4">
            <Clause name="payment" {...{ terms, set }} />
            <div className="grid gap-4 sm:grid-cols-2">
                {asked.map(([name, label, id]) => (
                    <ChoiceField
                        key={name}
                        id={id}
                        name={name}
                        label={label}
                        required={false}
                        value={terms[name] === null ? '' : terms[name] ? 'true' : 'false'}
                        choices={[...yesNo]}
                        onChange={(answer) => set({ [name]: answer === 'true' })}
                        onClear={() => set({ [name]: null })}
                    />
                ))}
            </div>
        </div>
    );
}

const CLAUSES = {
    payment: [proposalText.payment, 'terms-payment'],
    settlement: [proposalText.settlement, 'terms-settlement'],
    sucumbencia: [proposalText.sucumbencia, 'terms-sucumbencia'],
    adjustment_termination: [proposalText.adjustment, 'terms-adjustment'],
} as const;

function Clause({ name, terms, set }: PartProps & { name: keyof typeof CLAUSES }) {
    const [label, id] = CLAUSES[name];
    return (
        <FormField id={id} label={label}>
            <Textarea
                rows={2}
                maxLength={4000}
                value={terms[name]}
                onChange={({ target }) => set({ [name]: target.value })}
            />
        </FormField>
    );
}

type TermsFieldsProps = {
    terms: Terms;
    onChange: (terms: Terms) => void;
    area?: string | null;
    /** Only a proposal has a service to compare with; a template does not. */
    options?: PricingOptions;
    /** A template is refused without a way of charging and a validity; a draft may wait for both. */
    strict?: boolean;
    variant?: SectionProps['variant'];
};

/** Everything a proposal says, in the order it is thought: what for, how much, how it is paid, the rest. */
export function TermsFields({ terms, onChange, area, options, strict, variant }: TermsFieldsProps) {
    const set = (changes: Partial<Terms>) => onChange({ ...terms, ...changes });
    const part = { terms, set };
    return (
        <>
            <Section variant={variant} title={text.objectTitle}>
                <ObjectFields {...part} strict={strict} />
            </Section>
            <Section variant={variant} title={text.feesTitle}>
                <div className="space-y-4">
                    <FeeFields fee={terms.fee} area={area} required={strict} onChange={(fee) => set({ fee })} />
                    {options && <ReferenceFields value={terms} options={options} onChange={set} />}
                </div>
            </Section>
            <Section variant={variant} title={text.paymentTitle}>
                <PaymentFields {...part} />
            </Section>
            <Section variant={variant} title={text.clausesTitle}>
                <div className="space-y-4">
                    <Clause name="settlement" {...part} />
                    <Clause name="sucumbencia" {...part} />
                    <Clause name="adjustment_termination" {...part} />
                </div>
            </Section>
        </>
    );
}
