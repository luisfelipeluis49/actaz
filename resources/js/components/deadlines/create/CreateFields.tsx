import type { ReactNode } from 'react';

import { Reveal, Swap } from '../../motion';
import { FormField, Input, Notice, Section, Segmented, Select } from '../../ui';
import { AssigneePicker } from '../AssigneePicker';
import { SoftOffsetField, UNITS } from '../DeadlineFields';
import { WIDE } from '../FormDialog';
import { asksRecess, RecessField } from '../RecessField';
import { choiceClass, InlineError } from '../surface';
import { type CaseOption, type CourtOption, kindOptions, NATURES, placeOptions } from './options';
import { RareFields } from './RareFields';
import type { DeadlineFactsForm } from './useDeadlineCreateForm';

/** The three questions of "Novo prazo", each bound to the shared form hook. */

type Props = { f: DeadlineFactsForm };

export function Group({ title, children }: { title: string; children: ReactNode }) {
    return (
        <Section variant="plain" title={title} className="p-5 not-first:border-t not-first:border-border sm:p-6">
            <div className="grid gap-x-4 gap-y-5 sm:grid-cols-2">{children}</div>
        </Section>
    );
}

function KindField({ f }: Props) {
    const { data, errors } = f.form;
    const kinds = kindOptions(f.court);
    const hint = kinds.find(({ value }) => value === data.kind)?.hint;
    return (
        <div className="flex min-w-0 flex-col items-start gap-1.5 sm:col-span-2">
            <span aria-hidden="true" className="text-sm font-medium">
                Tipo de prazo
            </span>
            <Segmented
                label="Tipo de prazo"
                value={data.kind}
                options={kinds}
                onChange={f.setKind}
                className="max-sm:w-full max-sm:[&>button]:grow max-sm:[&>button]:px-1"
            />
            <p className="text-sm text-foreground-muted">
                <Swap value={hint}>{hint}</Swap>
            </p>
            <InlineError id="kind-error" error={errors.kind} role="alert" />
        </div>
    );
}

const PRESET_HINT = 'Preenche tipo, duração e título. Confira com a intimação: a lei ou o juiz pode fixar outro prazo.';

function PresetField({ f }: Props) {
    const hint = f.presets.find(({ value }) => value === f.preset)?.hint ?? PRESET_HINT;
    return (
        <FormField id="preset" label="Modelo (opcional)" hint={hint}>
            <Select
                value={f.preset}
                onChange={(e) => f.choosePreset(e.target.value)}
                placeholder="Nenhum"
                className="truncate"
                options={f.presets.map(({ value, label }) => ({ value, label }))}
            />
        </FormField>
    );
}

function NatureOption({ f, nature }: Props & { nature: (typeof NATURES)[number] }) {
    const { data, setData } = f.form;
    const id = `substantive_nature-${nature.value}`;
    return (
        <label
            htmlFor={id}
            className="flex cursor-pointer items-start gap-3 rounded-card border border-border p-4 transition-colors duration-300 hover:border-border-strong has-checked:border-accent/50 has-checked:bg-success-subtle/40"
        >
            <input
                id={id}
                type="radio"
                name="substantive_nature"
                value={nature.value}
                checked={data.substantive_nature === nature.value}
                onChange={() => setData('substantive_nature', nature.value)}
                aria-labelledby={`${id}-label`}
                aria-describedby={`${id}-hint`}
                className={`${choiceClass} mt-0.5`}
            />
            <span className="text-sm">
                <span id={`${id}-label`} className="font-medium">
                    {nature.label}
                </span>
                <span id={`${id}-hint`} className="mt-1 block text-[0.8125rem] leading-relaxed text-foreground-muted">
                    {nature.hint}
                </span>
            </span>
        </label>
    );
}

function NatureField({ f }: Props) {
    const error = f.form.errors.substantive_nature;
    return (
        <Reveal className={WIDE}>
            <fieldset aria-describedby={error ? 'substantive_nature-error' : undefined}>
                <legend className="mb-2 text-sm font-medium">Natureza do prazo material</legend>
                <div className="grid gap-3">
                    {NATURES.map((nature) => (
                        <NatureOption key={nature.value} f={f} nature={nature} />
                    ))}
                </div>
                <InlineError id="substantive_nature-error" error={error} role="alert" />
            </fieldset>
        </Reveal>
    );
}

export function CaseField({ f, cases }: Props & { cases: CaseOption[] }) {
    const { data, errors } = f.form;
    return (
        <FormField id="legal_case_id" label="Processo" error={errors.legal_case_id} required className={WIDE}>
            <Select
                value={data.legal_case_id}
                onChange={(e) => f.chooseCase(e.target.value)}
                placeholder="Selecione…"
                className="truncate"
                options={cases.map((c) => ({
                    value: String(c.id),
                    label: c.case_number ? `${c.case_number} — ${c.title}` : c.title,
                }))}
            />
        </FormField>
    );
}

/** `children` stands where the case is chosen. */
export function WhatItIs({ f, children }: Props & { children: ReactNode }) {
    const { data, setData, errors } = f.form;
    return (
        <Group title="O que é">
            {children}
            <FormField id="title" label="Título" error={errors.title} required className={WIDE}>
                <Input value={data.title} onChange={(e) => setData('title', e.target.value)} maxLength={255} />
            </FormField>
            <KindField f={f} />
            <PresetField f={f} />
            {data.kind === 'substantive' && <NatureField f={f} />}
        </Group>
    );
}

function LengthFields({ f }: Props) {
    const { data, setData, errors } = f.form;
    return (
        <div
            className={`${WIDE} grid gap-x-4 gap-y-5 sm:grid-cols-[minmax(0,1.15fr)_minmax(0,0.7fr)_minmax(0,1.15fr)]`}
        >
            <FormField id="trigger_date" label="Data do marco" error={errors.trigger_date} required>
                <Input
                    type="date"
                    value={data.trigger_date}
                    onChange={(e) => setData('trigger_date', e.target.value)}
                />
            </FormField>
            <FormField id="length" label="Duração" error={errors.length} required>
                <Input
                    type="number"
                    min={1}
                    max={3650}
                    value={data.length}
                    onChange={(e) => setData('length', e.target.value)}
                />
            </FormField>
            <FormField id="unit" label="Unidade" error={errors.unit}>
                <Select
                    value={data.unit}
                    onChange={(e) => setData('unit', e.target.value)}
                    placeholder={data.unit === '' ? 'Selecione…' : undefined}
                    options={UNITS[data.kind]}
                />
            </FormField>
        </div>
    );
}

function StfNotice({ f }: Props) {
    const { data, setData } = f.form;
    return (
        <Reveal className={WIDE}>
            <Notice tone="warning">
                <p id="stf-note">
                    No STF, &quot;DJ do dia&quot; é tratado como data de publicação (Res. STF 700/2020, art. 3º);
                    confirme a data de publicação na certidão do DJe.
                </p>
                <label className="mt-3 flex cursor-pointer items-start gap-2.5">
                    <input
                        id="personal_intimation"
                        type="checkbox"
                        checked={data.personal_intimation}
                        onChange={(e) => setData('personal_intimation', e.target.checked)}
                        aria-labelledby="personal_intimation-label"
                        aria-describedby="personal_intimation-hint"
                        className={`${choiceClass} mt-0.5`}
                    />
                    <span>
                        <span id="personal_intimation-label" className="font-medium">
                            Parte com prerrogativa de intimação pessoal
                        </span>
                        <span id="personal_intimation-hint" className="mt-0.5 block text-[0.8125rem] leading-relaxed">
                            Fazenda Pública, Ministério Público ou Defensoria (Res. STF 700/2020, art. 3º, § 2º). Só
                            então a intimação pelo portal pode ser o marco inicial.
                        </span>
                    </span>
                </label>
            </Notice>
        </Reveal>
    );
}

/** Asked once: the answer stays on the case, and its city holidays enter the count from then on. */
function PlaceField({ f, courts }: Props & { courts: CourtOption[] }) {
    const { data, setData, errors } = f.form;
    const court = f.selectedCase?.court_ref;
    if (!court) return null;
    return (
        <Reveal className={WIDE}>
            <FormField
                id="case_place"
                label="Em que comarca o processo corre?"
                error={errors.case_place}
                hint="Os feriados do lugar entram no cálculo. A resposta fica no processo e não é pedida de novo. Em recurso, é a sede do tribunal."
            >
                <Select
                    value={data.case_place}
                    onChange={(e) => setData('case_place', e.target.value)}
                    placeholder="Selecione…"
                    className="truncate"
                    options={placeOptions(court, courts)}
                />
            </FormField>
        </Reveal>
    );
}

export function CountsFrom({ f, courts }: Props & { courts: CourtOption[] }) {
    const { data, setData, errors } = f.form;
    return (
        <Group title="De onde conta">
            <FormField id="trigger_kind" label="Marco inicial" error={errors.trigger_kind} className={WIDE}>
                <Select
                    value={data.trigger_kind}
                    onChange={(e) => setData('trigger_kind', e.target.value)}
                    placeholder={data.trigger_kind === '' ? 'Selecione…' : undefined}
                    className="truncate"
                    options={f.triggers}
                />
            </FormField>
            {f.stf && <StfNotice f={f} />}
            <LengthFields f={f} />
            {asksRecess(data, f.live.preview, errors.recess_rule) && (
                <Reveal className={WIDE}>
                    <RecessField
                        value={data.recess_rule}
                        error={errors.recess_rule}
                        onChange={(value) => setData('recess_rule', value)}
                    />
                </Reveal>
            )}
            {f.asksPlace && <PlaceField f={f} courts={courts} />}
            <RareFields f={f} courts={courts} />
        </Group>
    );
}

export function InternalOffsetField({ f }: Props) {
    const { data, setData, errors } = f.form;
    return (
        <SoftOffsetField
            value={data.soft_offset_days}
            error={errors.soft_offset_days}
            onChange={(value) => setData('soft_offset_days', value)}
        />
    );
}

export function WhoCares({ f }: Props) {
    const { data, setData, errors } = f.form;
    return (
        <Group title="Quem cuida">
            <AssigneePicker
                caseId={data.legal_case_id}
                value={data.assignee_id}
                addToTeam={data.add_to_team}
                error={errors.assignee_id}
                onChange={(assignee_id, add_to_team) =>
                    setData((current) => ({ ...current, assignee_id, add_to_team }))
                }
            />
            <InternalOffsetField f={f} />
        </Group>
    );
}
