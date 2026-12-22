import { useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useId, useState } from 'react';

import { proposalListText as text } from '../../../i18n/proposals';
import { Reveal } from '../../motion';
import { Button, Dialog, FormField, Notice, Select } from '../../ui';
import { FeeFields, ReferenceFields } from './FeeFields';
import { LiveFees } from './FeeResult';
import { emptyFee, type Fee, type Opportunity, type PricingOptions, proposalPath, type Reference } from './types';

export type TemplateChoice = { id: number; name: string };

type DialogProps = {
    open: boolean;
    onClose: () => void;
    opportunity: Opportunity;
    templates: TemplateChoice[];
    options: PricingOptions;
};

type Pricing = { fee: Fee } & Reference;
const noPricing: Pricing = { fee: emptyFee, service_uf: null, minimum_id: null };

/** A draft takes the fees decided here only when a way of charging was chosen. */
function useNewProposal(opportunityId: number) {
    const [pricing, setPricing] = useState(noPricing);
    const form = useForm({ template_id: null as number | null });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, pricing: pricing.fee.mode ? pricing : null }));
        form.post(proposalPath(opportunityId));
    }
    return { form, pricing, submit, change: (changes: Partial<Pricing>) => setPricing({ ...pricing, ...changes }) };
}

type NewProposal = ReturnType<typeof useNewProposal>;

function ModelField({ form, templates }: Pick<NewProposal, 'form'> & Pick<DialogProps, 'templates'>) {
    return (
        <FormField label={text.model} error={form.errors.template_id}>
            <Select
                value={form.data.template_id ?? ''}
                placeholder={text.noModel}
                options={templates.map(({ id, name }) => ({ value: String(id), label: name }))}
                onChange={({ target }) =>
                    form.setData('template_id', target.value === '' ? null : Number(target.value))
                }
            />
        </FormField>
    );
}

type PricingProps = Pick<DialogProps, 'opportunity' | 'options'> &
    Pick<NewProposal, 'pricing' | 'change'> & { empty: string; children: ReactNode };

/** The fees, and what the rules say of them as they are typed. */
function PricingFields({ opportunity, options, pricing, change, empty, children }: PricingProps) {
    return (
        <>
            <FeeFields
                fee={pricing.fee}
                area={opportunity.practice_area}
                empty={empty}
                onChange={(fee) => change({ fee })}
            >
                {children}
            </FeeFields>
            {pricing.fee.mode && (
                <Reveal className="space-y-4">
                    <ReferenceFields value={pricing} options={options} onChange={change} />
                    <div className="rounded-card bg-surface-subtle p-4">
                        <LiveFees opportunityId={opportunity.id} fee={pricing.fee} reference={pricing} />
                    </div>
                </Reveal>
            )}
        </>
    );
}

/** Starts a draft: from a template if there is one, with the fees decided now or later. */
export function NewProposalDialog({ open, onClose, opportunity, templates, options }: DialogProps) {
    const id = useId();
    const { form, pricing, submit, change } = useNewProposal(opportunity.id);
    const { template_id: _model, ...others } = form.errors as Record<string, string | undefined>;
    const problems = Object.values(others).filter(Boolean);
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                {text.cancel}
            </Button>
            <Button type="submit" form={id} loading={form.processing}>
                {text.create}
            </Button>
        </>
    );
    const frame = { open, onClose, footer, title: text.start, description: text.startHint } as const;
    return (
        <Dialog {...frame} size="lg" closeOnBackdrop={false}>
            <form id={id} onSubmit={submit} className="space-y-4">
                {problems.length > 0 && (
                    <Notice tone="danger" role="alert">
                        {problems.join(' ')}
                    </Notice>
                )}
                <PricingFields
                    {...{ opportunity, options, pricing, change }}
                    empty={form.data.template_id === null ? text.modeLater : text.modeFromModel}
                >
                    <ModelField form={form} templates={templates} />
                </PricingFields>
            </form>
        </Dialog>
    );
}
