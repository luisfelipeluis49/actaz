import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import {
    AssigneeField,
    DoublingField,
    KindRadios,
    LengthUnitFields,
    PreviewBody,
    SoftOffsetField,
    UNITS,
} from '../deadlines/DeadlineFields';
import { InlineError, SectionCard } from '../deadlines/surface';
import { type CalculationPreview, useCalculationPreview } from '../deadlines/useCalculationPreview';
import { Reveal } from '../motion';
import { Button, FormField, Input } from '../ui';
import type { CaseSummary, PublicationView } from './PublicationDetails';

type Members = { id: number; name: string }[];

type DeadlineData = {
    title: string;
    kind: string;
    length: string;
    unit: string;
    doubled_reason: string;
    assignee_id: string;
    soft_offset_days: string;
};

/** The `/prazos/calculo` preview URL: the trigger is always the DJEN availability date. */
function previewUrl(data: DeadlineData, publication: PublicationView, legalCase: CaseSummary) {
    const params = new URLSearchParams({
        legal_case_id: String(legalCase.id),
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
    if (publication.court_ref) {
        params.set('court_ref', publication.court_ref);
    }
    return `/erp/juridico/prazos/calculo?${params.toString()}`;
}

function usePublicationDeadlineForm(action: string, publication: PublicationView, suggestedUserId: number | null) {
    const form = useForm<DeadlineData>({
        title: publication.communication_type ? `Prazo — ${publication.communication_type}` : '',
        kind: 'procedural',
        length: '15',
        unit: 'business_days',
        doubled_reason: '',
        assignee_id: suggestedUserId ? String(suggestedUserId) : '',
        soft_offset_days: '2',
    });
    const setKind = (kind: string) =>
        form.setData((current) => ({
            ...current,
            kind,
            unit: UNITS[kind][0].value,
            doubled_reason: kind === 'procedural' ? current.doubled_reason : '',
        }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => ({
            ...values,
            length: Number(values.length),
            soft_offset_days: Number(values.soft_offset_days),
            assignee_id: values.assignee_id === '' ? null : Number(values.assignee_id),
            doubled_reason: values.doubled_reason === '' ? null : values.doubled_reason,
        }));
        form.post(action, { preserveScroll: true });
    };
    return { form, setKind, submit };
}

function DeadlineFormFields({ d, members }: { d: ReturnType<typeof usePublicationDeadlineForm>; members: Members }) {
    const { data, setData, errors } = d.form;
    return (
        <>
            <FormField id="title" label="Título" error={errors.title}>
                <Input maxLength={255} value={data.title} onChange={(e) => setData('title', e.target.value)} />
            </FormField>
            <KindRadios kind={data.kind} error={errors.kind} onChange={d.setKind} />
            <LengthUnitFields data={data} errors={errors} onChange={(key, value) => setData(key, value)} />
            {data.kind === 'procedural' && (
                <Reveal>
                    <DoublingField
                        value={data.doubled_reason}
                        error={errors.doubled_reason}
                        onChange={(value) => setData('doubled_reason', value)}
                    />
                </Reveal>
            )}
            <div className="grid gap-4 sm:grid-cols-2">
                <SoftOffsetField
                    value={data.soft_offset_days}
                    error={errors.soft_offset_days}
                    onChange={(value) => setData('soft_offset_days', value)}
                />
                <AssigneeField
                    value={data.assignee_id}
                    error={errors.assignee_id}
                    members={members}
                    onChange={(value) => setData('assignee_id', value)}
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
            <PreviewBody preview={preview} idle="Calculando…" />
        </section>
    );
}

/** "Gerar prazo a partir desta publicação": the deadline engine computes from the DJEN availability date. */
export function PublicationDeadlineForm({
    action,
    publication,
    legalCase,
    members,
    suggestedUserId,
}: {
    action: string;
    publication: PublicationView;
    legalCase: CaseSummary;
    members: Members;
    suggestedUserId: number | null;
}) {
    const d = usePublicationDeadlineForm(action, publication, suggestedUserId);
    const preview = useCalculationPreview(previewUrl(d.form.data, publication, legalCase));
    const caseError = (d.form.errors as Record<string, string | undefined>).legal_case_id;
    return (
        <SectionCard id="new-deadline-title" title="Gerar prazo a partir desta publicação">
            <div className="grid gap-6 xl:grid-cols-2">
                <form onSubmit={d.submit} noValidate className="space-y-4">
                    <p className="text-sm text-foreground-muted">
                        Marco inicial: disponibilização no DJEN em{' '}
                        <strong className="text-foreground">{formatPlainDateBR(publication.availability_date)}</strong>.
                        Confirme a duração e os demais campos; o cálculo é feito pelo motor de prazos.
                    </p>
                    <InlineError id="legal_case_id-error" error={caseError} role="alert" />
                    <DeadlineFormFields d={d} members={members} />
                    <Button type="submit" disabled={d.form.processing}>
                        Salvar prazo
                    </Button>
                </form>
                <PreviewSection preview={preview} />
            </div>
        </SectionCard>
    );
}
