import { useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { Reveal } from '../../motion';
import { Button, cn, FormField, Input, Notice, Textarea } from '../../ui';
import { courtUnitStrings } from '../../../i18n/publications';
import { formatPlainDateBR } from '../CalculationTrail';
import { CourtUnitField, type CourtUnits } from '../CourtUnitField';
import { legendClass, PreviewBody } from '../DeadlineFields';
import { HandDateGivesWay } from '../HandDateGivesWay';
import { AwaitsCheck } from '../PendingReviews';
import { choiceClass, InlineError } from '../surface';
import {
    type CalculationPreview,
    type CurrentDeadline,
    previewFatalDate,
    useCalculationPreview,
} from '../useCalculationPreview';
import { type DeadlineView, type ReviewView, TRIGGER_LABEL } from './types';

type Decision = 'keep' | 'recalculate' | 'cancel';

/** The deadline's saved unit (`8.26/12`), or empty when it was saved without one. */
const savedUnit = (deadline: DeadlineView) => (deadline.court_ref?.includes('/') ? deadline.court_ref : '');

/** The units on offer; a saved unit that is no longer listed stays selectable, so it is never dropped unseen. */
function unitChoices(courtUnits: CourtUnits, saved: string): CourtUnits['units'] {
    const listed = courtUnits.units.some((unit) => unit.code === saved);
    return saved === '' || listed
        ? courtUnits.units
        : [...courtUnits.units, { code: saved, label: courtUnitStrings.saved }];
}

/** What to send as the unit: nothing when there is no choice to make, the bare court when none is chosen. */
function sentCourt(units: CourtUnits['units'], chosen: string, court: string | null): string {
    return units.length === 0 ? '' : chosen || (court ?? '');
}

const reviewPath = ({ id }: ReviewView) => `/erp/juridico/prazos/revisoes-publicacao/${id}`;

/** The deadline a decision would change now: the preview knows a newer one than the page. */
function deadlineNow(preview: CalculationPreview, deadline: DeadlineView): CurrentDeadline {
    if (preview.ready && 'current' in preview && preview.current) return preview.current;
    const { fatal_deadline, revision, set_by_hand } = deadline;
    return { fatal_deadline, revision, hand_basis: set_by_hand ? 'set' : null };
}

function useDecisionForm(
    review: ReviewView,
    deadline: DeadlineView,
    suggestedTriggerDate: string | null,
    courtUnits: CourtUnits,
) {
    // The deadline this page showed when it opened: a refusal brings another one, and the choice was about the first.
    const seen_revision = useState(deadline.revision)[0];
    // G4/G5 (#107): the form always starts on "keep", so nothing changes unless the lawyer chooses it.
    const form = useForm({
        decision: 'keep' as Decision,
        trigger_date: suggestedTriggerDate ?? '',
        confirmed_fatal_deadline: '',
        court_ref: savedUnit(deadline),
        reason: '',
    });
    const { decision, trigger_date, court_ref } = form.data;
    const units = unitChoices(courtUnits, savedUnit(deadline));
    const courtRef = sentCourt(units, court_ref, courtUnits.court);
    const asks = decision === 'recalculate' && trigger_date !== '';
    const count = new URLSearchParams({ trigger_date, court_ref: courtRef }).toString();
    const preview = useCalculationPreview(asks ? `${reviewPath(review)}/calculo?${count}` : null);
    const previewFatal = previewFatalDate(preview);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((current) => ({
            ...current,
            confirmed_fatal_deadline: current.decision === 'recalculate' ? (previewFatal ?? '') : '',
            court_ref: current.decision === 'recalculate' ? courtRef : '',
            seen_revision,
        }));
        form.post(`${reviewPath(review)}/decisao`, { preserveScroll: true });
    };
    const now = deadlineNow(preview, deadline);
    const outdated = now.revision !== seen_revision || deadline.revision !== seen_revision;
    return { form, units, preview, previewFatal, now, outdated, submit };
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

type FormState = ReturnType<typeof useDecisionForm>;

/** Someone changed the deadline after this page opened: nothing can be decided from here any more (#519). */
function Outdated({ now }: { now: CurrentDeadline }) {
    return (
        <Notice tone="danger" role="alert" title="Este prazo mudou depois que você abriu esta página">
            O prazo fatal em vigor é {formatPlainDateBR(now.fatal_deadline)}
            {now.hand_basis && ', informado manualmente'}. Recarregue a página e confira os dados antes de decidir.
        </Notice>
    );
}

function NewCount({ d }: { d: FormState }) {
    const fatal = d.previewFatal;
    return (
        <section aria-labelledby="preview-title" aria-live="polite">
            <h3 id="preview-title" className="mb-2 text-sm font-semibold text-foreground">
                Novo cálculo
            </h3>
            {fatal && (
                <p className="mb-2 text-sm">
                    Prazo fatal: {formatPlainDateBR(d.now.fatal_deadline)} →{' '}
                    <strong className="tabular-nums">{formatPlainDateBR(fatal)}</strong>
                </p>
            )}
            {d.now.hand_basis && <HandDateGivesWay className="mb-2 text-sm font-medium" saving="o novo cálculo" />}
            <PreviewBody preview={d.preview} idle="Informe a data para calcular." />
        </section>
    );
}

function RecalculateFields({ d, deadline }: { d: FormState; deadline: DeadlineView }) {
    const { data, setData, errors } = d.form;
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
            {d.units.length > 0 && (
                <CourtUnitField
                    value={data.court_ref}
                    units={d.units}
                    error={errors.court_ref}
                    onChange={(value) => setData('court_ref', value)}
                />
            )}
            <NewCount d={d} />
        </div>
    );
}

function submitLabel(decision: Decision, previewFatal: string | null) {
    if (decision === 'recalculate' && previewFatal) {
        return `Aplicar novo prazo fatal (${formatPlainDateBR(previewFatal)})`;
    }
    return decision === 'cancel' ? 'Cancelar o prazo' : 'Manter o prazo';
}

function ReasonField({ d }: { d: FormState }) {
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
    courtUnits,
}: {
    review: ReviewView;
    deadline: DeadlineView;
    suggestedTriggerDate: string | null;
    courtUnits: CourtUnits;
}) {
    const d = useDecisionForm(review, deadline, suggestedTriggerDate, courtUnits);
    if (deadline.awaits_check) return <AwaitsCheck />;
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
            {d.outdated && data.decision !== 'keep' && <Outdated now={d.now} />}
            <Button type="submit" disabled={processing || (data.decision === 'recalculate' && !d.previewFatal)}>
                {submitLabel(data.decision, d.previewFatal)}
            </Button>
        </form>
    );
}
