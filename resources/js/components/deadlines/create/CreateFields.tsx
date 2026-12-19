import { FormField, Input, Select } from '../../ui';
import { legendClass } from '../DeadlineFields';
import { choiceClass, InlineError } from '../surface';
import { type CaseOption, type CourtOption, NATURES, PORTAL_TRIGGERS, PRESETS } from './options';
import type { DeadlineCreateForm } from './useDeadlineCreateForm';

/** Field groups of the "Novo prazo" form, each bound to the shared form hook. */

type Props = { f: DeadlineCreateForm };

export function CaseAndTitleFields({ f, cases }: Props & { cases: CaseOption[] }) {
    const { data, setData, errors } = f.form;
    return (
        <>
            <FormField id="legal_case_id" label="Processo" error={errors.legal_case_id}>
                <Select
                    value={data.legal_case_id}
                    onChange={(e) => setData('legal_case_id', e.target.value)}
                    placeholder="Selecione…"
                    required
                    options={cases.map((c) => ({
                        value: String(c.id),
                        label: c.case_number ? `${c.case_number} — ${c.title}` : c.title,
                    }))}
                />
            </FormField>
            <FormField
                id="preset"
                label="Modelo (opcional)"
                hint="Preenche tipo, natureza e duração. A memória de cálculo mostra a data original e a prorrogada."
            >
                <Select value={f.preset} onChange={(e) => f.choosePreset(e.target.value)} placeholder="Nenhum">
                    {PRESETS.map((p) => (
                        <option key={p.value} value={p.value}>
                            {p.label}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="title" label="Título" error={errors.title}>
                <Input value={data.title} onChange={(e) => setData('title', e.target.value)} maxLength={255} required />
            </FormField>
        </>
    );
}

export function TriggerFields({ f }: Props) {
    const { data, setData, errors } = f.form;
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField id="trigger_kind" label="Marco inicial" error={errors.trigger_kind}>
                <Select
                    value={data.trigger_kind}
                    onChange={(e) => setData('trigger_kind', e.target.value)}
                    options={f.triggers}
                />
            </FormField>
            <FormField id="trigger_date" label="Data do marco inicial" error={errors.trigger_date}>
                <Input
                    type="date"
                    value={data.trigger_date}
                    onChange={(e) => setData('trigger_date', e.target.value)}
                    required
                />
            </FormField>
        </div>
    );
}

export function StfNotice({ f }: Props) {
    const { data, setData } = f.form;
    return (
        <div className="space-y-2 rounded-control border border-warning bg-warning-subtle p-3 text-sm text-warning-emphasis">
            <p id="stf-note">
                No STF, &quot;DJ do dia&quot; é tratado como data de publicação (Res. STF 700/2020, art. 3º); confirme a
                data de publicação na certidão do DJe.
            </p>
            <div className="flex items-start gap-2">
                <input
                    id="personal_intimation"
                    type="checkbox"
                    checked={data.personal_intimation}
                    onChange={(e) => setData('personal_intimation', e.target.checked)}
                    aria-describedby="personal_intimation-hint"
                    className={`${choiceClass} mt-1`}
                />
                <div>
                    <label htmlFor="personal_intimation" className="font-medium">
                        Parte com prerrogativa de intimação pessoal
                    </label>
                    <p id="personal_intimation-hint" className="text-xs">
                        Fazenda Pública, Ministério Público ou Defensoria (Res. STF 700/2020, art. 3º, § 2º). Só então a
                        intimação pelo portal pode ser o marco inicial.
                    </p>
                </div>
            </div>
        </div>
    );
}

export function PortalFieldset({ f }: Props) {
    const { data, setData, errors } = f.form;
    return (
        <fieldset className="space-y-3 rounded-control border border-border p-3">
            <legend className="px-1 text-sm font-medium text-foreground">Mesma intimação pelo portal (opcional)</legend>
            <p id="alternate-hint" className="text-xs text-foreground-muted">
                Se o ato também foi intimado pelo portal do tribunal, informe aqui: as duas datas são calculadas e a
                mais cedo é adotada (Tema 1.180 STJ × Res. CNJ 455/2022).
            </p>
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField
                    id="alternate_trigger_kind"
                    label="Tipo da intimação pelo portal"
                    error={errors.alternate_trigger_kind}
                >
                    <Select
                        value={data.alternate_trigger_kind}
                        onChange={(e) => setData('alternate_trigger_kind', e.target.value)}
                        placeholder="Não houve"
                        options={PORTAL_TRIGGERS}
                    />
                </FormField>
                <FormField id="alternate_trigger_date" label="Data no portal" error={errors.alternate_trigger_date}>
                    <Input
                        type="date"
                        value={data.alternate_trigger_date}
                        onChange={(e) => setData('alternate_trigger_date', e.target.value)}
                    />
                </FormField>
            </div>
        </fieldset>
    );
}

function NatureOption({ f, nature }: Props & { nature: (typeof NATURES)[number] }) {
    const { data, setData } = f.form;
    const id = `substantive_nature-${nature.value}`;
    return (
        <div className="flex items-start gap-2">
            <input
                id={id}
                type="radio"
                name="substantive_nature"
                value={nature.value}
                checked={data.substantive_nature === nature.value}
                onChange={() => setData('substantive_nature', nature.value)}
                aria-describedby={`${id}-hint`}
                className={`${choiceClass} mt-1`}
            />
            <div>
                <label htmlFor={id} className="font-medium text-foreground">
                    {nature.label}
                </label>
                <p id={`${id}-hint`} className="text-xs text-foreground-muted">
                    {nature.hint}
                </p>
            </div>
        </div>
    );
}

export function NatureFieldset({ f }: Props) {
    const error = f.form.errors.substantive_nature;
    return (
        <fieldset aria-describedby={error ? 'substantive_nature-error' : undefined}>
            <legend className={legendClass}>Natureza do prazo material</legend>
            <div className="mt-2 space-y-3 text-sm">
                {NATURES.map((nature) => (
                    <NatureOption key={nature.value} f={f} nature={nature} />
                ))}
            </div>
            <InlineError id="substantive_nature-error" error={error} />
        </fieldset>
    );
}

export function CourtField({ f, courts }: Props & { courts: CourtOption[] }) {
    const { data, setData, errors } = f.form;
    const caseCourt = f.selectedCase?.court_ref;
    return (
        <FormField
            id="court_ref"
            label="Tribunal"
            error={errors.court_ref}
            hint={
                caseCourt
                    ? `Sem seleção, usa o tribunal do número CNJ do processo: ${caseCourt}.`
                    : 'O calendário forense do tribunal escolhido entra no cálculo.'
            }
        >
            <Select
                value={data.court_ref}
                onChange={(e) => setData('court_ref', e.target.value)}
                placeholder="Tribunal não informado"
                options={courts.map((c) => ({ value: c.code, label: c.label }))}
            />
        </FormField>
    );
}
