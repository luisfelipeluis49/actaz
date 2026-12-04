import { Head, Link, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import {
    DecimalField,
    Errors,
    Field,
    buttonClass,
    fieldClass,
    linkClass,
    minimumPath,
    panelClass,
    primaryClass,
    templatePath,
    type Minimum,
} from '../../../../components/crm/ProposalFields';
import { practiceAreas } from '../../../../i18n/crm';
import { formatCurrencyBRL } from '../../../../i18n/pt-BR';
import { proposalText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';
import { AreaField } from './Templates';

interface Props {
    firm: { name: string };
    minimums: Minimum[];
    states: string[];
    default_uf: string | null;
}

export default function Minimums({ firm, minimums, states, default_uf }: Props) {
    const [selected, setSelected] = useState<number>();
    const minimum = minimums.find((row) => row.id === selected);
    const uf = useForm({ uf: default_uf ?? '' });
    return (
        <ErpLayout compact firmName={firm.name} title={text.feeTable}>
            <Head title={text.feeTable} />
            <div className="mx-auto max-w-6xl space-y-4">
                <Link href={templatePath} className={linkClass}>
                    {text.templates}
                </Link>
                <form
                    className={panelClass}
                    aria-label={text.firmUf}
                    onSubmit={(e) => {
                        e.preventDefault();
                        uf.patch('/erp/crm/propostas/uf-padrao', { preserveScroll: true });
                    }}
                >
                    <div className="flex flex-wrap items-end gap-3">
                        <UfField
                            label={text.firmUf}
                            states={states}
                            value={uf.data.uf}
                            onChange={(value) => uf.setData('uf', value)}
                        />
                        <button type="submit" className={buttonClass} disabled={uf.processing}>
                            {text.saveUf}
                        </button>
                    </div>
                    <Errors errors={uf.errors} />
                </form>
                <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]">
                    <section className={panelClass}>
                        <h2 className="text-lg font-semibold">{text.feeTableEntries}</h2>
                        {minimums.length ? (
                            <ul className="divide-y divide-slate-200">
                                {minimums.map((row) => (
                                    <li key={row.id} className="space-y-1 py-3">
                                        <h3 className="font-semibold [overflow-wrap:anywhere]">
                                            {row.uf} · {row.service}
                                        </h3>
                                        <p className="text-sm">
                                            {row.practice_area
                                                ? practiceAreas[row.practice_area as keyof typeof practiceAreas]
                                                : text.allAreas}
                                            {' · '}
                                            {formatCurrencyBRL(row.minimum_cents)}
                                        </p>
                                        <button
                                            type="button"
                                            className={linkClass}
                                            aria-label={`${text.change} ${row.service} (${row.uf})`}
                                            onClick={() => setSelected(row.id)}
                                        >
                                            {text.change}
                                        </button>
                                    </li>
                                ))}
                            </ul>
                        ) : (
                            <p className="text-sm">{text.noMinimums}</p>
                        )}
                    </section>
                    <MinimumForm
                        key={minimum?.id ?? 'new'}
                        minimum={minimum}
                        states={states}
                        defaultUf={default_uf}
                        onDone={() => setSelected(undefined)}
                    />
                </div>
            </div>
        </ErpLayout>
    );
}

function UfField({
    label,
    states,
    value,
    onChange,
}: {
    label: string;
    states: string[];
    value: string;
    onChange: (state: string) => void;
}) {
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

function MinimumForm({
    minimum,
    states,
    defaultUf,
    onDone,
}: {
    minimum?: Minimum;
    states: string[];
    defaultUf: string | null;
    onDone: () => void;
}) {
    const form = useForm({
        uf: minimum?.uf ?? defaultUf ?? '',
        service: minimum?.service ?? '',
        practice_area: minimum?.practice_area ?? null,
        minimum_cents: minimum?.minimum_cents ?? null,
    });
    const [reset, setReset] = useState(0);
    const href = minimum ? `${minimumPath}/${minimum.id}` : minimumPath;

    function save(e: FormEvent<HTMLFormElement>) {
        e.preventDefault();
        form.submit(minimum ? 'patch' : 'post', href, {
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
        <form className={panelClass} aria-labelledby="minimum-form-heading" onSubmit={save}>
            <h2 id="minimum-form-heading" className="text-lg font-semibold">
                {minimum ? text.change : text.add}
            </h2>
            <UfField
                label={text.uf}
                states={states}
                value={form.data.uf}
                onChange={(value) => form.setData('uf', value)}
            />
            <Field label={text.serviceName}>
                <input
                    className={fieldClass}
                    required
                    maxLength={120}
                    value={form.data.service}
                    onChange={(e) => form.setData('service', e.target.value)}
                />
            </Field>
            <AreaField value={form.data.practice_area} onChange={(value) => form.setData('practice_area', value)} />
            <DecimalField
                key={reset}
                label={text.minimumAmount}
                required
                value={form.data.minimum_cents}
                onChange={(value) => form.setData('minimum_cents', value)}
            />
            <Errors errors={form.errors} />
            <div className="flex flex-wrap gap-2">
                <button type="submit" className={primaryClass} disabled={form.processing}>
                    {text.saveSettings}
                </button>
                {minimum && (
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
