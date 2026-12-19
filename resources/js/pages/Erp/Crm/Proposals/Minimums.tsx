import { Head, Link, useForm } from '@inertiajs/react';
import { useState } from 'react';
import {
    DecimalField,
    Errors,
    Field,
    buttonClass,
    fieldClass,
    linkClass,
    minimumPath,
    panelClass,
    templatePath,
    type Minimum,
} from '../../../../components/crm/ProposalFields';
import {
    AreaField,
    SettingsActions,
    SettingsList,
    settingsHeading,
    UfField,
    useSettingsSubmit,
} from '../../../../components/crm/ProposalSettings';
import { practiceAreas } from '../../../../i18n/crm';
import { formatCurrencyBRL } from '../../../../i18n/pt-BR';
import { proposalText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    minimums: Minimum[];
    states: string[];
    default_uf: string | null;
}

function FirmUfForm({ states, defaultUf }: { states: string[]; defaultUf: string | null }) {
    const uf = useForm({ uf: defaultUf ?? '' });
    return (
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
    );
}

const areaLabel = (area: string | null) => (area ? practiceAreas[area as keyof typeof practiceAreas] : text.allAreas);

function ServiceField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
    return (
        <Field label={text.serviceName}>
            <input
                className={fieldClass}
                required
                maxLength={120}
                value={value}
                onChange={(e) => onChange(e.target.value)}
            />
        </Field>
    );
}

type FormProps = { minimum?: Minimum; states: string[]; defaultUf: string | null; onDone: () => void };

function MinimumForm({ minimum, states, defaultUf, onDone }: FormProps) {
    const form = useForm({
        uf: minimum?.uf ?? defaultUf ?? '',
        service: minimum?.service ?? '',
        practice_area: minimum?.practice_area ?? null,
        minimum_cents: minimum?.minimum_cents ?? null,
    });
    const href = minimum ? `${minimumPath}/${minimum.id}` : minimumPath;
    const { reset, save, remove } = useSettingsSubmit(form, href, Boolean(minimum), onDone);
    return (
        <form className={panelClass} aria-labelledby="minimum-form-heading" onSubmit={save}>
            <h2 id="minimum-form-heading" className={settingsHeading}>
                {minimum ? text.change : text.add}
            </h2>
            <UfField
                label={text.uf}
                states={states}
                value={form.data.uf}
                onChange={(value) => form.setData('uf', value)}
            />
            <ServiceField value={form.data.service} onChange={(value) => form.setData('service', value)} />
            <AreaField value={form.data.practice_area} onChange={(value) => form.setData('practice_area', value)} />
            <DecimalField
                key={reset}
                label={text.minimumAmount}
                required
                value={form.data.minimum_cents}
                onChange={(value) => form.setData('minimum_cents', value)}
            />
            <Errors errors={form.errors} />
            <SettingsActions
                editing={Boolean(minimum)}
                processing={form.processing}
                onCancel={onDone}
                onRemove={remove}
            />
        </form>
    );
}

export default function Minimums({ firm, minimums, states, default_uf }: Props) {
    const [selected, setSelected] = useState<number>();
    const minimum = minimums.find((row) => row.id === selected);
    const entries = minimums.map((row) => ({
        id: row.id,
        title: `${row.uf} · ${row.service}`,
        detail: `${areaLabel(row.practice_area)} · ${formatCurrencyBRL(row.minimum_cents)}`,
        changeLabel: `${text.change} ${row.service} (${row.uf})`,
    }));
    return (
        <ErpLayout compact firmName={firm.name} title={text.feeTable}>
            <Head title={text.feeTable} />
            <div className="mx-auto max-w-6xl space-y-4">
                <Link href={templatePath} className={linkClass}>
                    {text.templates}
                </Link>
                <FirmUfForm states={states} defaultUf={default_uf} />
                <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]">
                    <SettingsList
                        title={text.feeTableEntries}
                        empty={text.noMinimums}
                        entries={entries}
                        onSelect={setSelected}
                    />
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
