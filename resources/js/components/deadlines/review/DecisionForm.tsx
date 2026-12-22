import { useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { Reveal } from '../../motion';
import { Button, cn, FormField, Input, Textarea } from '../../ui';
import { formatPlainDateBR } from '../CalculationTrail';
import { legendClass, PreviewBody } from '../DeadlineFields';
import { choiceClass, InlineError } from '../surface';
import { previewFatalDate, useCalculationPreview } from '../useCalculationPreview';
import { type DeadlineView, type ReviewView, TRIGGER_LABEL } from './types';

type Decision = 'keep' | 'recalculate' | 'cancel';

function useDecisionForm(review: ReviewView, suggestedTriggerDate: string | null) {
    // G4/G5 (#107): the form always starts on "keep", so nothing changes unless the lawyer chooses it.
    const form = useForm({
        decision: 'keep' as Decision,
        trigger_date: suggestedTriggerDate ?? '',
        confirmed_fatal_deadline: '',
        reason: '',
    });
    const { decision, trigger_date } = form.data;
    const preview = useCalculationPreview(
        decision !== 'recalculate' || trigger_date === ''
            ? null
            : `/erp/juridico/prazos/revisoes-publicacao/${review.id}/calculo?trigger_date=${trigger_date}`,
    );
    const previewFatal = previewFatalDate(preview);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((current) => ({
            ...current,
            confirmed_fatal_deadline: current.decision === 'recalculate' ? (previewFatal ?? '') : '',
        }));
        form.post(`/erp/juridico/prazos/revisoes-publicacao/${review.id}/decisao`, { preserveScroll: true });
    };
    return { form, preview, previewFatal, submit };
}

function DecisionOption({
    value,
    current,
    disabled = false,
    onChange,
    children,
}: {
    value: Decision;
    current: Decision;
    disabled?: boolean;
    onChange: (value: Decision) => void;
    children: ReactNode;
}) {
    return (
        <label className={cn('flex items-start gap-2', disabled && 'text-foreground-muted opacity-70')}>
            <input
                type="radio"
                name="decision"
                value={value}
                disabled={disabled}
                checked={current === value}
                onChange={() => onChange(value)}
                className={`${choiceClass} mt-1`}
            />
            <span>{children}</span>
        </label>
    );
}

function DecisionRadios({
    decision,
    deadline,
    error,
    onChange,
}: {
    decision: Decision;
    deadline: DeadlineView;
    error?: string;
    onChange: (value: Decision) => void;
}) {
    return (
        <fieldset aria-describedby={error ? 'decision-error' : undefined}>
            <legend className={legendClass}>O que fazer com este prazo?</legend>
            <div className="mt-2 space-y-2 text-sm text-foreground">
                <DecisionOption value="keep" current={decision} onChange={onChange}>
                    <strong>Manter</strong> — nada muda no prazo.
                </DecisionOption>
                <DecisionOption
                    value="recalculate"
                    current={decision}
                    disabled={!(deadline.is_open && deadline.can_recalculate)}
                    onChange={onChange}
                >
                    <strong>Recalcular</strong> — mesma regra, com a data do marco inicial que você confirmar.
                    {!deadline.can_recalculate && ' (Indisponível: prazo cadastrado sem os dados do cálculo.)'}
                </DecisionOption>
                <DecisionOption value="cancel" current={decision} disabled={!deadline.is_open} onChange={onChange}>
                    <strong>Cancelar</strong> — o prazo deixa de constar como aberto.
                </DecisionOption>
            </div>
            <InlineError id="decision-error" error={error} />
        </fieldset>
    );
}

function RecalculateFields({ d, deadline }: { d: ReturnType<typeof useDecisionForm>; deadline: DeadlineView }) {
    const { data, setData, errors } = d.form;
    const fatal = d.previewFatal;
    return (
        <div className="space-y-4">
            <FormField
                id="trigger_date"
                label={`Data do marco inicial (${TRIGGER_LABEL[deadline.trigger_kind ?? ''] ?? 'marco'})`}
                error={errors.trigger_date}
            >
                <Input
                    type="date"
                    value={data.trigger_date}
                    onChange={(e) => setData('trigger_date', e.target.value)}
                />
            </FormField>
            <section aria-labelledby="preview-title" aria-live="polite">
                <h3 id="preview-title" className="mb-2 text-sm font-semibold text-foreground">
                    Novo cálculo
                </h3>
                {fatal && (
                    <p className="mb-2 text-sm">
                        Prazo fatal: {formatPlainDateBR(deadline.fatal_deadline)} →{' '}
                        <strong className="tabular-nums">{formatPlainDateBR(fatal)}</strong>
                    </p>
                )}
                <PreviewBody preview={d.preview} idle="Informe a data para calcular." />
            </section>
        </div>
    );
}

function submitLabel(decision: Decision, previewFatal: string | null) {
    if (decision === 'recalculate' && previewFatal) {
        return `Aplicar novo prazo fatal (${formatPlainDateBR(previewFatal)})`;
    }
    return decision === 'cancel' ? 'Cancelar o prazo' : 'Manter o prazo';
}

function ReasonField({ d }: { d: ReturnType<typeof useDecisionForm> }) {
    const { data, setData, errors } = d.form;
    return (
        <FormField
            id="reason"
            label={data.decision === 'cancel' ? 'Motivo do cancelamento' : 'Observação (opcional)'}
            error={errors.reason}
        >
            <Textarea
                rows={3}
                value={data.reason}
                maxLength={1000}
                required={data.decision === 'cancel'}
                onChange={(e) => setData('reason', e.target.value)}
            />
        </FormField>
    );
}

/** Keep, recalculate (with a live preview) or cancel the deadline whose publication changed (#91, #107). */
export function DecisionForm({
    review,
    deadline,
    suggestedTriggerDate,
}: {
    review: ReviewView;
    deadline: DeadlineView;
    suggestedTriggerDate: string | null;
}) {
    const d = useDecisionForm(review, suggestedTriggerDate);
    const { data, setData, errors, processing } = d.form;
    return (
        <form onSubmit={d.submit} className="space-y-5" noValidate>
            <DecisionRadios
                decision={data.decision}
                deadline={deadline}
                error={errors.decision}
                onChange={(value) => setData('decision', value)}
            />
            {data.decision === 'recalculate' && (
                <Reveal>
                    <RecalculateFields d={d} deadline={deadline} />
                </Reveal>
            )}
            <ReasonField d={d} />
            <Button type="submit" disabled={processing || (data.decision === 'recalculate' && !d.previewFatal)}>
                {submitLabel(data.decision, d.previewFatal)}
            </Button>
        </form>
    );
}
