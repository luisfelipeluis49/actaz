import { Head, Link, useForm } from '@inertiajs/react';
import { useState } from 'react';
import {
    ClauseFields,
    Errors,
    FeeFields,
    Field,
    fieldClass,
    linkClass,
    minimumPath,
    panelClass,
    templatePath,
    type Terms,
} from '../../../../components/crm/ProposalFields';
import {
    AreaField,
    SettingsActions,
    SettingsList,
    settingsHeading,
    useSettingsSubmit,
} from '../../../../components/crm/ProposalSettings';
import { feeModes, proposalText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Template {
    id: number;
    name: string;
    practice_area: string | null;
    terms: Terms;
}

type FormProps = { template?: Template; initial: Terms; onDone: () => void };

function TemplateForm({ template, initial, onDone }: FormProps) {
    const form = useForm({
        name: template?.name ?? '',
        practice_area: template?.practice_area ?? null,
        terms: template?.terms ?? initial,
    });
    const href = template ? `${templatePath}/${template.id}` : templatePath;
    const { reset, save, remove } = useSettingsSubmit(form, href, Boolean(template), onDone);
    return (
        <form className={panelClass} aria-labelledby="template-form-heading" onSubmit={save}>
            <h2 id="template-form-heading" className={settingsHeading}>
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
            <SettingsActions
                editing={Boolean(template)}
                processing={form.processing}
                onCancel={onDone}
                onRemove={remove}
            />
        </form>
    );
}

type Props = { firm: { name: string }; templates: Template[]; default_terms: Terms };

export default function Templates({ firm, templates, default_terms }: Props) {
    const [selected, setSelected] = useState<number>();
    const template = templates.find((row) => row.id === selected);
    const entries = templates.map((row) => ({
        id: row.id,
        title: row.name,
        detail: row.terms.fee.mode ? feeModes[row.terms.fee.mode] : text.choose,
        changeLabel: `${text.change} ${row.name}`,
    }));
    return (
        <ErpLayout compact firmName={firm.name} title={text.templates}>
            <Head title={text.templates} />
            <div className="mx-auto max-w-6xl space-y-4">
                <Link href={minimumPath} className={linkClass}>
                    {text.feeTable}
                </Link>
                <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.6fr)]">
                    <SettingsList
                        title={text.templateEntries}
                        empty={text.noTemplates}
                        entries={entries}
                        onSelect={setSelected}
                    />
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
