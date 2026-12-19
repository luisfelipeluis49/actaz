import type { ReactNode } from 'react';

import { FormField, Input } from '../ui';
import type { EntryForm } from './useEntryForm';

type FlagKey = 'civil_holiday' | 'outage_late_night' | 'outage_extension_granted';

function Checkbox(props: { form: EntryForm; name: FlagKey; describedBy?: string; children: ReactNode }) {
    const { form, name } = props;
    return (
        <div className="flex items-start gap-2 text-sm">
            <input
                id={name}
                type="checkbox"
                checked={form.data[name]}
                onChange={(e) => form.setData(name, e.target.checked)}
                aria-describedby={props.describedBy}
                className="ax-focus-ring mt-1 size-4 accent-primary"
            />
            <label htmlFor={name} className="text-foreground">
                {props.children}
            </label>
        </div>
    );
}

function FlagError({ form, name }: { form: EntryForm; name: FlagKey }) {
    const error = form.errors[name];
    return error ? (
        <p id={`${name}-error`} className="text-sm text-danger">
            {error}
        </p>
    ) : null;
}

export function CivilHolidayField({ form }: { form: EntryForm }) {
    return (
        <div className="rounded-control border border-border p-4">
            <Checkbox form={form} name="civil_holiday" describedBy="civil_holiday-hint">
                Também é feriado civil (lei estadual ou municipal)
            </Checkbox>
            <p id="civil_holiday-hint" className="mt-1 text-sm text-foreground-muted">
                Marque só se a lei torna o dia feriado em todo o local deste lançamento (ex.: 9 de julho em São Paulo).
                Feriado civil prorroga prazos materiais extrajudiciais (Código Civil, art. 132, § 1º); feriado apenas
                forense, não.
            </p>
        </div>
    );
}

function OutageVerdict({ extends: extendsDeadline }: { extends: boolean }) {
    const tone = extendsDeadline
        ? 'bg-success-subtle text-success-emphasis'
        : 'bg-warning-subtle text-warning-emphasis';
    return (
        <p role="status" className={`rounded-control px-3 py-2 text-sm ${tone}`}>
            {extendsDeadline
                ? 'Esta indisponibilidade prorroga o dia do começo ou do vencimento que cair nela.'
                : 'Esta indisponibilidade não prorroga prazos: fica registrada e aparece como aviso no cálculo.'}
        </p>
    );
}

function OutageMinutesField({ form }: { form: EntryForm }) {
    const { data, errors } = form;
    return (
        <FormField
            id="outage_daytime_minutes"
            label="Minutos de indisponibilidade entre 6h e 23h"
            error={errors.outage_daytime_minutes}
            hint="Some todos os períodos do dia, contínuos ou não. Informe 0 se não houve."
        >
            <Input
                type="number"
                min={0}
                max={1020}
                value={data.outage_daytime_minutes}
                onChange={(e) => form.setData('outage_daytime_minutes', e.target.value)}
                required
            />
        </FormField>
    );
}

export function OutageFieldset({ form, outageExtends }: { form: EntryForm; outageExtends: boolean }) {
    const { errors } = form;
    return (
        <fieldset className="space-y-4 rounded-control border border-border p-4">
            <legend className="px-1 text-sm font-medium text-foreground">
                Indisponibilidade (Res. CNJ 185/2013, Art. 11)
            </legend>
            <OutageMinutesField form={form} />
            <Checkbox
                form={form}
                name="outage_late_night"
                describedBy={errors.outage_late_night ? 'outage_late_night-error' : undefined}
            >
                Houve indisponibilidade entre 23h e 24h
            </Checkbox>
            <FlagError form={form} name="outage_late_night" />
            <Checkbox
                form={form}
                name="outage_extension_granted"
                describedBy={errors.outage_extension_granted ? 'outage_extension_granted-error' : undefined}
            >
                Ato do tribunal (portaria ou certidão) concede a prorrogação
            </Checkbox>
            <FlagError form={form} name="outage_extension_granted" />
            <OutageVerdict extends={outageExtends} />
        </fieldset>
    );
}
