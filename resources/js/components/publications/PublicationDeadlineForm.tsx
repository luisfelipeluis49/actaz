import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { courtUnitStrings } from '../../i18n/publications';
import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { CourtUnitField, type CourtUnits } from '../deadlines/CourtUnitField';
import { AssigneePicker } from '../deadlines/AssigneePicker';
import { initialCreateData, withKind } from '../deadlines/create/options';
import { DoublingField, KindRadios, LengthUnitFields, PreviewBody, SoftOffsetField } from '../deadlines/DeadlineFields';
import { asksRecess, RecessField } from '../deadlines/RecessField';
import { choiceClass, InlineError, SectionCard } from '../deadlines/surface';
import { type CalculationPreview, useCalculationPreview } from '../deadlines/useCalculationPreview';
import { Reveal } from '../motion';
import { Button, FormField, Input } from '../ui';
import type { CaseSummary, PublicationView } from './PublicationDetails';

/** The units of the case's court, and the one the publication's organ names exactly (#430), else the case's own. */
export interface PublicationCourt extends CourtUnits {
    suggested: { code: string; organ: string | null } | null;
    /** Nobody said yet where the case runs. */
    asks_place: boolean;
}

type DeadlineData = {
    title: string;
    kind: string;
    length: string;
    unit: string;
    doubled_reason: string;
    recess_rule: string;
    court_ref: string;
    /** The unit is also the place of the case, for its next deadlines. */
    remember_place: boolean;
    assignee_id: string;
    add_to_team: boolean;
    soft_offset_days: string;
};

/** The `/prazos/calculo` preview URL: the trigger is always the DJEN availability date. */
function previewUrl(data: DeadlineData, publication: PublicationView, legalCase: CaseSummary, court: string | null) {
    if (data.length === '') return null;
    const params = new URLSearchParams({
        legal_case_id: String(legalCase.id),
        publication_id: String(publication.id),
        kind: data.kind,
        trigger_kind: 'availability',
        trigger_date: publication.availability_date,
        length: data.length,
        unit: data.unit,
        soft_offset_days: data.soft_offset_days,
    });
    if (data.doubled_reason !== '') {
        params.set('doubled_reason', data.doubled_reason);
    }
    if (data.recess_rule !== '') {
        params.set('recess_rule', data.recess_rule);
    }
    const courtRef = data.court_ref || court;
    if (courtRef) {
        params.set('court_ref', courtRef);
    }
    return `/erp/juridico/prazos/calculo?${params.toString()}`;
}

function usePublicationDeadlineForm(
    action: string,
    publication: PublicationView,
    legalCase: CaseSummary,
    suggestedUserId: number | null,
    suggestedUnit: string,
) {
    const usual = initialCreateData(legalCase.id, legalCase.criminal);
    const form = useForm<DeadlineData>({
        title: publication.communication_type ? `Prazo — ${publication.communication_type}` : '',
        kind: usual.kind,
        length: usual.length,
        unit: usual.unit,
        doubled_reason: '',
        recess_rule: '',
        court_ref: suggestedUnit,
        remember_place: false,
        assignee_id: suggestedUserId ? String(suggestedUserId) : '',
        add_to_team: false,
        soft_offset_days: '2',
    });
    const setKind = (kind: string) => form.setData((current) => withKind(current, kind));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => ({
            ...values,
            length: Number(values.length),
            soft_offset_days: Number(values.soft_offset_days),
            assignee_id: values.assignee_id === '' ? null : Number(values.assignee_id),
            doubled_reason: values.doubled_reason === '' ? null : values.doubled_reason,
            recess_rule: values.recess_rule === '' ? null : values.recess_rule,
            court_ref: values.court_ref === '' ? null : values.court_ref,
            remember_place: values.remember_place && values.court_ref !== '',
        }));
        form.post(action, { preserveScroll: true });
    };
    return { form, setKind, submit };
}

const filledHint = (organ: string | null) =>
    organ === null ? courtUnitStrings.fromCase : courtUnitStrings.fromOrgan(organ);

/** Never ticked in advance: one publication may run elsewhere than the case. */
function RememberPlace({ checked, onChange }: { checked: boolean; onChange: (checked: boolean) => void }) {
    return (
        <label className="flex cursor-pointer items-start gap-2.5 text-sm">
            <input
                id="remember_place"
                type="checkbox"
                checked={checked}
                onChange={(event) => onChange(event.target.checked)}
                aria-labelledby="remember_place-label"
                aria-describedby="remember_place-hint"
                className={`${choiceClass} mt-0.5`}
            />
            <span>
                <span id="remember_place-label">{courtUnitStrings.remember}</span>
                <span id="remember_place-hint" className="mt-0.5 block text-[0.8125rem] text-foreground-muted">
                    {courtUnitStrings.rememberHint}
                </span>
            </span>
        </label>
    );
}

function UnitField({ d, court }: { d: ReturnType<typeof usePublicationDeadlineForm>; court: PublicationCourt }) {
    const { data, setData, errors } = d.form;
    if (court.units.length === 0) {
        return null;
    }
    const filledFrom = court.suggested?.code === data.court_ref ? court.suggested : null;
    return (
        <>
            <CourtUnitField
                value={data.court_ref}
                units={court.units}
                hint={filledFrom ? filledHint(filledFrom.organ) : undefined}
                error={errors.court_ref}
                onChange={(value) => setData('court_ref', value)}
            />
            {court.asks_place && data.court_ref !== '' && (
                <Reveal>
                    <RememberPlace
                        checked={data.remember_place}
                        onChange={(checked) => setData('remember_place', checked)}
                    />
                </Reveal>
            )}
        </>
    );
}

type FieldsProps = {
    d: ReturnType<typeof usePublicationDeadlineForm>;
    caseId: number;
    court: string | null;
    preview: CalculationPreview;
};

/** What the date is counted by: the kind, the length and what the law adds to it. */
function CountFields({ d, court, preview }: Omit<FieldsProps, 'caseId'>) {
    const { data, setData, errors } = d.form;
    return (
        <>
            <KindRadios kind={data.kind} court={data.court_ref || court} error={errors.kind} onChange={d.setKind} />
            <LengthUnitFields data={data} errors={errors} onChange={(key, value) => setData(key, value)} />
            {asksRecess(data, preview, errors.recess_rule) && (
                <Reveal>
                    <RecessField
                        value={data.recess_rule}
                        error={errors.recess_rule}
                        onChange={(value) => setData('recess_rule', value)}
                    />
                </Reveal>
            )}
            {data.kind !== 'substantive' && (
                <Reveal>
                    <DoublingField
                        kind={data.kind}
                        value={data.doubled_reason}
                        error={errors.doubled_reason}
                        onChange={(value) => setData('doubled_reason', value)}
                    />
                </Reveal>
            )}
        </>
    );
}

function DeadlineFormFields({ d, caseId, court, preview }: FieldsProps) {
    const { data, setData, errors } = d.form;
    return (
        <>
            <FormField id="title" label="Título" error={errors.title}>
                <Input maxLength={255} value={data.title} onChange={(e) => setData('title', e.target.value)} />
            </FormField>
            <CountFields d={d} court={court} preview={preview} />
            <div className="grid gap-4 sm:grid-cols-2">
                <SoftOffsetField
                    value={data.soft_offset_days}
                    error={errors.soft_offset_days}
                    onChange={(value) => setData('soft_offset_days', value)}
                />
                <AssigneePicker
                    caseId={caseId}
                    value={data.assignee_id}
                    addToTeam={data.add_to_team}
                    error={errors.assignee_id}
                    onChange={(assignee_id, add_to_team) =>
                        setData((current) => ({ ...current, assignee_id, add_to_team }))
                    }
                />
            </div>
        </>
    );
}

function PreviewSection({ preview }: { preview: CalculationPreview }) {
    return (
        <section aria-labelledby="preview-title" aria-live="polite">
            <h3 id="preview-title" className="mb-3 text-sm font-semibold text-foreground">
                Prévia do cálculo
            </h3>
            <PreviewBody preview={preview} idle="Informe a duração do prazo." />
        </section>
    );
}

/** "Gerar prazo a partir desta publicação": the deadline engine computes from the DJEN availability date. */
export function PublicationDeadlineForm({
    action,
    publication,
    legalCase,
    suggestedUserId,
    court,
}: {
    action: string;
    publication: PublicationView;
    legalCase: CaseSummary;
    suggestedUserId: number | null;
    court: PublicationCourt;
}) {
    const d = usePublicationDeadlineForm(action, publication, legalCase, suggestedUserId, court.suggested?.code ?? '');
    const preview = useCalculationPreview(previewUrl(d.form.data, publication, legalCase, court.court));
    const caseError = (d.form.errors as Record<string, string | undefined>).legal_case_id;
    return (
        <SectionCard id="new-deadline-title" title="Gerar prazo a partir desta publicação">
            <div className="grid gap-6 xl:grid-cols-2">
                <form onSubmit={d.submit} noValidate className="min-w-0 space-y-4">
                    <p className="text-sm text-foreground-muted">
                        Marco inicial: disponibilização no DJEN em{' '}
                        <strong className="text-foreground">{formatPlainDateBR(publication.availability_date)}</strong>.
                        Confirme a duração e os demais campos; o cálculo é feito pelo motor de prazos.
                    </p>
                    <InlineError id="legal_case_id-error" error={caseError} role="alert" />
                    <UnitField d={d} court={court} />
                    <DeadlineFormFields d={d} caseId={legalCase.id} court={court.court} preview={preview} />
                    <Button type="submit" disabled={d.form.processing}>
                        Salvar prazo
                    </Button>
                </form>
                <PreviewSection preview={preview} />
            </div>
        </SectionCard>
    );
}
