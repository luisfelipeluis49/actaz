import type { InertiaFormProps } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { contactSources, practiceAreas, reportText } from '../../i18n/crm';
import { Button, FormField, Input, Select } from '../ui';

export type ReportFilterData = { de: string; ate: string; area: string; canal: string };

type FilterProps = {
    form: InertiaFormProps<ReportFilterData>;
    errors: Record<string, string | undefined>;
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

const areaOptions = Object.entries(practiceAreas).map(([value, label]) => ({ value, label }));
const channelOptions = Object.entries(contactSources).map(([value, label]) => ({ value, label }));

function MonthField({
    name,
    label,
    form,
    errors,
}: Omit<FilterProps, 'onSubmit'> & { name: 'de' | 'ate'; label: string }) {
    return (
        <FormField id={`report-${name}`} label={label} error={errors[name]}>
            <Input
                name={name}
                type="month"
                value={form.data[name]}
                onChange={(e) => form.setData(name, e.target.value)}
            />
        </FormField>
    );
}

type SelectFieldProps = Omit<FilterProps, 'onSubmit'> & {
    name: 'area' | 'canal';
    label: string;
    options: { value: string; label: string }[];
};

function SelectField({ name, label, options, form, errors }: SelectFieldProps) {
    return (
        <FormField id={`report-${name}`} label={label} error={errors[name]}>
            <Select
                name={name}
                value={form.data[name]}
                onChange={(e) => form.setData(name, e.target.value)}
                placeholder={reportText.all}
                options={options}
            />
        </FormField>
    );
}

/** Period, area and channel filters. Every control has a visible label (audited in #133). */
export function ReportFilters({ form, errors, onSubmit }: FilterProps) {
    const shared = { form, errors };
    return (
        <form
            onSubmit={onSubmit}
            noValidate
            className="grid gap-4 rounded-card border border-border bg-surface p-4 shadow-elev-1 sm:grid-cols-2 lg:grid-cols-4"
        >
            <fieldset className="contents">
                <legend className="sr-only">{reportText.filters}</legend>
                <MonthField name="de" label={reportText.from} {...shared} />
                <MonthField name="ate" label={reportText.to} {...shared} />
                <SelectField name="area" label={reportText.area} options={areaOptions} {...shared} />
                <SelectField name="canal" label={reportText.channel} options={channelOptions} {...shared} />
            </fieldset>
            <div className="flex flex-wrap items-center gap-3 sm:col-span-2 lg:col-span-4">
                <Button type="submit" loading={form.processing}>
                    {reportText.apply}
                </Button>
                <p className="text-sm text-foreground-muted">{reportText.defaults}</p>
            </div>
        </form>
    );
}
