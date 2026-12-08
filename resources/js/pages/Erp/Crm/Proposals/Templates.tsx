import { Head, Link, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import {
    ClauseFields,
    Errors,
    FeeFields,
    Field,
    buttonClass,
    fieldClass,
    linkClass,
    minimumPath,
    panelClass,
    primaryClass,
    templatePath,
    type Terms,
} from '../../../../components/crm/ProposalFields';
import { practiceAreas } from '../../../../i18n/crm';
import { feeModes, proposalText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Template {
    id: number;
    name: string;
    practice_area: string | null;
    terms: Terms;
}

export default function Templates({
    firm,
    templates,
    default_terms,
}: {
    firm: { name: string };
    templates: Template[];
    default_terms: Terms;
}) {
    const [selected, setSelected] = useState<number>();
    const template = templates.find((row) => row.id === selected);
    return (
        <ErpLayout compact firmName={firm.name} title={text.templates}>
            <Head title={text.templates} />
            <div className="mx-auto max-w-6xl space-y-4">
                <Link href={minimumPath} className={linkClass}>
                    {text.feeTable}
                </Link>
                <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.6fr)]">
                    <section className={panelClass}>
                        <h2 className="text-lg font-semibold">{text.templateEntries}</h2>
                        {templates.length ? (
                            <ul className="divide-y divide-slate-200">
                                {templates.map((row) => (
                                    <li key={row.id} className="space-y-1 py-3">
                                        <h3 className="font-semibold [overflow-wrap:anywhere]">{row.name}</h3>
                                        <p className="text-sm">
                                            {row.terms.fee.mode ? feeModes[row.terms.fee.mode] : text.choose}
                                        </p>
                                        <button
                                            type="button"
                                            className={linkClass}
                                            aria-label={`${text.change} ${row.name}`}
                                            onClick={() => setSelected(row.id)}
                                        >
                                            {text.change}
                                        </button>
                                    </li>
                                ))}
                            </ul>
                        ) : (
                            <p className="text-sm">{text.noTemplates}</p>
                        )}
                    </section>
                    <TemplateForm
                        key={template?.id ?? 'new'}
                        template={template}
                        initial={default_terms}
                        onDone={() => setSelected(undefined)}
                    />
                </div>
            </div>
        </ErpLayout>
    );
}

function TemplateForm({ template, initial, onDone }: { template?: Template; initial: Terms; onDone: () => void }) {
    const form = useForm({
        name: template?.name ?? '',
        practice_area: template?.practice_area ?? null,
        terms: template?.terms ?? initial,
    });
    const [reset, setReset] = useState(0);
    const href = template ? `${templatePath}/${template.id}` : templatePath;

    function save(e: FormEvent<HTMLFormElement>) {
        e.preventDefault();
        form.submit(template ? 'patch' : 'post', href, {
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
    return (
        <form className={panelClass} aria-labelledby="template-form-heading" onSubmit={save}>
            <h2 id="template-form-heading" className="text-lg font-semibold">
                {template ? text.change : text.add}
            </h2>
            <Field label={text.name}>
                <input
                    className={fieldClass}
                    required
                    maxLength={100}
                    value={form.data.name}
                    onChange={(e) => form.setData('name', e.target.value)}
                />
            </Field>
            <AreaField value={form.data.practice_area} onChange={(value) => form.setData('practice_area', value)} />
            <FeeFields
                key={reset}
                fee={form.data.terms.fee}
                area={form.data.practice_area}
                onChange={(fee) => form.setData('terms', { ...form.data.terms, fee })}
            />
            <ClauseFields terms={form.data.terms} onChange={(terms) => form.setData('terms', terms)} />
            <Errors errors={form.errors} />
            <div className="flex flex-wrap gap-2">
                <button type="submit" className={primaryClass} disabled={form.processing}>
                    {text.saveSettings}
                </button>
                {template && (
                    <>
                        <button type="button" className={buttonClass} disabled={form.processing} onClick={onDone}>
                            {text.cancel}
                        </button>
                        <button type="button" className={buttonClass} disabled={form.processing} onClick={remove}>
                            {text.remove}
                        </button>
                    </>
                )}
            </div>
        </form>
    );
}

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
