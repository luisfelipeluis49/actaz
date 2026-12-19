import { Link, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import { proposalStatuses, proposalText as text } from '../../i18n/proposals';
import { formatDateBR } from '../../i18n/pt-BR';
import {
    buttonClass,
    emptyFee,
    Errors,
    type Fee,
    FeeFields,
    Field,
    fieldClass,
    LiveFees,
    linkClass,
    type Opportunity,
    panelClass,
    type PricingOptions,
    primaryClass,
    type Reference,
    ReferenceFields,
    type Version,
} from './ProposalFields';

const headingClass = 'font-serif text-xl leading-tight text-foreground';

type Templates = { id: number; name: string }[];
type CreateForm = ReturnType<typeof useCreateForm>;

function useCreateForm() {
    return useForm({ template_id: null as number | null });
}

function TemplateSelect({ create, templates }: { create: CreateForm; templates: Templates }) {
    return (
        <Field label={text.model}>
            <select
                className={fieldClass}
                value={create.data.template_id ?? ''}
                onChange={(e) => create.setData('template_id', e.target.value === '' ? null : Number(e.target.value))}
            >
                <option value="">{text.noTemplate}</option>
                {templates.map((model) => (
                    <option key={model.id} value={model.id}>
                        {model.name}
                    </option>
                ))}
            </select>
        </Field>
    );
}

function StartButtons({ create, fee }: { create: CreateForm; fee: Fee }) {
    return (
        <div className="flex flex-wrap gap-2">
            <button className={buttonClass} type="submit" formNoValidate disabled={create.processing}>
                {text.start}
            </button>
            <button
                className={primaryClass}
                type="submit"
                id="use-calculation"
                disabled={create.processing || fee.mode === null}
            >
                {text.startWithFees}
            </button>
        </div>
    );
}

type StartProps = { opportunity: Opportunity; templates: Templates; options: PricingOptions; base: string };

/** Fee calculator plus "start a proposal" (blank, from a template, or with the calculated fees). */
export function ProposalStartForm({ opportunity, templates, options, base }: StartProps) {
    const [fee, setFee] = useState<Fee>(emptyFee);
    const [reference, setReference] = useState<Reference>({ service_uf: null, minimum_id: null });
    const create = useCreateForm();
    function start(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const button = (event.nativeEvent as SubmitEvent).submitter;
        create.transform((data) => ({
            ...data,
            pricing: button?.id === 'use-calculation' ? { fee, ...reference } : null,
        }));
        create.post(base);
    }
    return (
        <form
            onSubmit={start}
            aria-labelledby="fee-calculator-heading"
            className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]"
        >
            <section className={panelClass}>
                <h2 id="fee-calculator-heading" className={headingClass}>
                    {text.calculator}
                </h2>
                <FeeFields fee={fee} area={opportunity.practice_area} onChange={setFee} />
                <ReferenceFields value={reference} options={options} onChange={setReference} />
            </section>
            <section className={panelClass}>
                <h2 className={headingClass}>{text.findings}</h2>
                <LiveFees fee={fee} {...reference} opportunityId={opportunity.id} />
                <TemplateSelect create={create} templates={templates} />
                <Errors errors={create.errors} />
                <StartButtons create={create} fee={fee} />
            </section>
        </form>
    );
}

export function VersionHistory({ versions, base }: { versions: Version[]; base: string }) {
    return (
        <section className={panelClass} aria-labelledby="proposal-history-heading">
            <h2 id="proposal-history-heading" className={headingClass}>
                {text.history}
            </h2>
            {versions.length ? (
                <ul className="divide-y divide-border">
                    {versions.map((version) => (
                        <li key={version.id} className="flex flex-wrap items-baseline justify-between gap-2 py-3">
                            <Link className={linkClass} href={`${base}/${version.id}`}>
                                {text.proposal} {version.series_id ?? version.id} · {text.version} {version.version}
                            </Link>
                            <span className="text-sm text-foreground-muted">
                                {proposalStatuses[version.status]}
                                {version.valid_until
                                    ? ` · ${text.validUntil} ${formatDateBR(version.valid_until)}`
                                    : ''}
                            </span>
                        </li>
                    ))}
                </ul>
            ) : (
                <p className="text-sm text-foreground-muted">{text.none}</p>
            )}
        </section>
    );
}
