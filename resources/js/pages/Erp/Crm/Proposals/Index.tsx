import { Link, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import {
    Errors,
    FeeFields,
    Field,
    LiveFees,
    ReferenceFields,
    buttonClass,
    emptyFee,
    fieldClass,
    linkClass,
    minimumPath,
    panelClass,
    primaryClass,
    proposalPath,
    templatePath,
    type Fee,
    type Opportunity,
    type PricingOptions,
    type Terms,
    type Version,
} from '../../../../components/crm/ProposalFields';
import { proposalStatuses, proposalText as text } from '../../../../i18n/proposals';
import { formatDateBR } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props extends PricingOptions {
    firm: { name: string };
    opportunity: Opportunity;
    templates: { id: number; name: string }[];
    versions: Version[];
    can_manage: boolean;
    can_manage_settings: boolean;
}

export default function Index(props: Props) {
    const { firm, opportunity, templates, versions, can_manage, can_manage_settings } = props;
    const base = proposalPath(opportunity.id);
    const [fee, setFee] = useState<Fee>(emptyFee);
    const [reference, setReference] = useState<Pick<Terms, 'service_uf' | 'minimum_id'>>({
        service_uf: null,
        minimum_id: null,
    });
    const create = useForm({ template_id: null as number | null });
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
        <ErpLayout compact firmName={firm.name} title={text.title}>
            <div className="mx-auto max-w-6xl space-y-5">
                <div className="flex flex-wrap items-baseline justify-between gap-3">
                    <Link href={`/erp/crm/contacts/${opportunity.contact_id}`} className={linkClass}>
                        {opportunity.title}
                    </Link>
                    {can_manage_settings && (
                        <nav aria-label={text.title} className="flex flex-wrap gap-4 text-sm">
                            <Link href={templatePath} className={linkClass}>
                                {text.templates}
                            </Link>
                            <Link href={minimumPath} className={linkClass}>
                                {text.feeTable}
                            </Link>
                        </nav>
                    )}
                </div>
                {can_manage && (
                    <form
                        onSubmit={start}
                        aria-labelledby="fee-calculator-heading"
                        className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]"
                    >
                        <section className={panelClass}>
                            <h2 id="fee-calculator-heading" className="text-lg font-semibold">
                                {text.calculator}
                            </h2>
                            <FeeFields fee={fee} area={opportunity.practice_area} onChange={setFee} />
                            <ReferenceFields value={reference} options={props} onChange={setReference} />
                        </section>
                        <section className={panelClass}>
                            <h2 className="text-lg font-semibold">{text.findings}</h2>
                            <LiveFees fee={fee} {...reference} opportunityId={opportunity.id} />
                            <Field label={text.model}>
                                <select
                                    className={fieldClass}
                                    value={create.data.template_id ?? ''}
                                    onChange={(e) =>
                                        create.setData(
                                            'template_id',
                                            e.target.value === '' ? null : Number(e.target.value),
                                        )
                                    }
                                >
                                    <option value="">{text.noTemplate}</option>
                                    {templates.map((model) => (
                                        <option key={model.id} value={model.id}>
                                            {model.name}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                            <Errors errors={create.errors} />
                            <div className="flex flex-wrap gap-2">
                                <button
                                    className={buttonClass}
                                    type="submit"
                                    formNoValidate
                                    disabled={create.processing}
                                >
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
                        </section>
                    </form>
                )}
                <section className={panelClass} aria-labelledby="proposal-history-heading">
                    <h2 id="proposal-history-heading" className="text-lg font-semibold">
                        {text.history}
                    </h2>
                    {versions.length ? (
                        <ul className="divide-y divide-slate-200">
                            {versions.map((version) => (
                                <li
                                    key={version.id}
                                    className="flex flex-wrap items-baseline justify-between gap-2 py-3"
                                >
                                    <Link className={linkClass} href={`${base}/${version.id}`}>
                                        {text.proposal} {version.series_id ?? version.id} · {text.version}{' '}
                                        {version.version}
                                    </Link>
                                    <span className="text-sm text-slate-700">
                                        {proposalStatuses[version.status]}
                                        {version.valid_until
                                            ? ` · ${text.validUntil} ${formatDateBR(version.valid_until)}`
                                            : ''}
                                    </span>
                                </li>
                            ))}
                        </ul>
                    ) : (
                        <p className="text-sm">{text.none}</p>
                    )}
                </section>
            </div>
        </ErpLayout>
    );
}
