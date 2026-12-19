import { formatTimestampBR } from '../../i18n/cases';
import { crm, funnelText, interactionDirections, interactionKinds, interactionText as text } from '../../i18n/crm';
import { Button } from '../ui';
import { CrmField, crmButton, crmField } from './Fields';
import {
    type InteractionFormData,
    type InteractionLog,
    type InteractionLogForm,
    interactionAuthor,
    isScheduling,
} from './useInteractionLog';

const control = `${crmField} min-w-0`;

type FormProps = {
    log: InteractionLog;
    opportunities: { id: number; title: string }[];
    legalAccess: boolean;
    requireOpportunity: boolean;
};

const adminKinds = ['ligacao', 'email', 'agendamento', 'documentos'];

function KindSelect({ form, legalAccess }: { form: InteractionLogForm; legalAccess: boolean }) {
    const kinds = Object.entries(interactionKinds).filter(([kind]) => legalAccess || adminKinds.includes(kind));
    return (
        <CrmField id="interaction-kind" label={crm.type} error={form.errors.kind}>
            <select
                id="interaction-kind"
                required
                className={control}
                value={form.data.kind}
                aria-invalid={Boolean(form.errors.kind)}
                aria-describedby={form.errors.kind ? 'interaction-kind-error' : undefined}
                onChange={(event) => {
                    const kind = event.target.value as InteractionFormData['kind'];
                    const restrictedOutbound = !legalAccess && (kind === 'email' || kind === 'ligacao');
                    form.setData({
                        ...form.data,
                        kind,
                        direction: restrictedOutbound ? 'saida' : form.data.direction,
                        for_scheduling: restrictedOutbound,
                    });
                }}
            >
                <option value="">{text.selectKind}</option>
                {kinds.map(([kind, label]) => (
                    <option key={kind} value={kind}>
                        {label}
                    </option>
                ))}
            </select>
        </CrmField>
    );
}

function DirectionSelect({ form, legalAccess }: { form: InteractionLogForm; legalAccess: boolean }) {
    const outboundContact = form.data.kind === 'email' || form.data.kind === 'ligacao';
    const directions = Object.entries(interactionDirections).filter(
        ([direction]) => legalAccess || !outboundContact || direction === 'saida',
    );
    return (
        <CrmField id="interaction-direction" label={text.direction} error={form.errors.direction}>
            <select
                id="interaction-direction"
                required
                className={control}
                value={form.data.direction}
                aria-invalid={Boolean(form.errors.direction)}
                aria-describedby={form.errors.direction ? 'interaction-direction-error' : undefined}
                onChange={(event) => form.setData('direction', event.target.value as InteractionFormData['direction'])}
            >
                <option value="" disabled>
                    {text.selectDirection}
                </option>
                {directions.map(([direction, label]) => (
                    <option key={direction} value={direction}>
                        {label}
                    </option>
                ))}
            </select>
        </CrmField>
    );
}

function OpportunitySelect({ log, opportunities, requireOpportunity }: Omit<FormProps, 'legalAccess'>) {
    const { form } = log;
    return (
        <CrmField
            id="interaction-opportunity"
            label={requireOpportunity ? funnelText.interactionOpportunityRequired : funnelText.interactionOpportunity}
            error={form.errors.opportunity_id}
        >
            <select
                id="interaction-opportunity"
                className={control}
                value={form.data.opportunity_id}
                required={requireOpportunity}
                aria-invalid={Boolean(form.errors.opportunity_id)}
                aria-describedby={form.errors.opportunity_id ? 'interaction-opportunity-error' : undefined}
                onChange={(event) => form.setData('opportunity_id', event.target.value)}
            >
                {!requireOpportunity && <option value="">{funnelText.noLinkedOpportunity}</option>}
                {opportunities.map(({ id, title }) => (
                    <option key={id} value={id}>
                        {title}
                    </option>
                ))}
            </select>
        </CrmField>
    );
}

function WhenAndSummary({ form }: { form: InteractionLogForm }) {
    return (
        <>
            <CrmField id="interaction-when" label={text.when} error={form.errors.occurred_at}>
                <input
                    id="interaction-when"
                    type="datetime-local"
                    required
                    className={control}
                    value={form.data.occurred_at}
                    aria-invalid={Boolean(form.errors.occurred_at)}
                    aria-describedby={form.errors.occurred_at ? 'interaction-when-error' : undefined}
                    onChange={(event) => form.setData('occurred_at', event.target.value)}
                />
            </CrmField>
            <p id="interaction-privacy" className="text-sm text-foreground-muted">
                {text.privacy}
            </p>
            <CrmField id="interaction-summary" label={text.summary} error={form.errors.summary}>
                <textarea
                    id="interaction-summary"
                    rows={3}
                    required
                    maxLength={2000}
                    className={control}
                    value={form.data.summary}
                    aria-invalid={Boolean(form.errors.summary)}
                    aria-describedby={
                        form.errors.summary ? 'interaction-privacy interaction-summary-error' : 'interaction-privacy'
                    }
                    onChange={(event) => form.setData('summary', event.target.value)}
                />
            </CrmField>
        </>
    );
}

function FormIntro({ log, legalAccess }: { log: InteractionLog; legalAccess: boolean }) {
    const { correction, form } = log;
    return (
        <>
            <h3
                id="interaction-form"
                ref={log.formHeading}
                tabIndex={-1}
                className="text-sm font-semibold text-foreground"
            >
                {correction ? text.saveCorrection : text.add}
            </h3>
            {correction && (
                <p className="text-sm text-foreground-muted">
                    {interactionKinds[correction.kind]} · {formatTimestampBR(correction.occurred_at)} ·{' '}
                    {interactionAuthor(correction)}. {text.correctionHelp}
                </p>
            )}
            {form.errors.corrects_interaction_id && (
                <p ref={log.errorSummary} tabIndex={-1} className="text-sm font-medium text-danger">
                    {form.errors.corrects_interaction_id}
                </p>
            )}
            <p className="text-sm text-foreground-muted">{text.required}</p>
            {!legalAccess && <p className="text-sm text-foreground-muted">{text.administrative}</p>}
        </>
    );
}

function SchedulingCheckbox({ form }: { form: InteractionLogForm }) {
    return (
        <label className="flex items-center gap-2 text-sm text-foreground">
            <input
                type="checkbox"
                className="ax-focus-ring size-4 accent-primary"
                checked={form.data.for_scheduling}
                onChange={(event) => form.setData('for_scheduling', event.target.checked)}
            />
            {text.scheduling}
        </label>
    );
}

/** Log or correct an interaction. A correction keeps only the date and summary fields. */
export function InteractionForm(props: FormProps) {
    const { log, legalAccess } = props;
    const { form, correction } = log;
    return (
        <form
            onSubmit={log.submit}
            className="space-y-3 border-b border-border pb-4"
            aria-labelledby="interaction-form"
        >
            <FormIntro log={log} legalAccess={legalAccess} />
            {!correction && (
                <div className="grid gap-3 sm:grid-cols-2">
                    <KindSelect form={form} legalAccess={legalAccess} />
                    <DirectionSelect form={form} legalAccess={legalAccess} />
                </div>
            )}
            {!correction && props.opportunities.length > 0 && <OpportunitySelect {...props} />}
            {isScheduling(form.data) && legalAccess && <SchedulingCheckbox form={form} />}
            <WhenAndSummary form={form} />
            <div className="flex flex-wrap items-center gap-2">
                <button className={crmButton} disabled={form.processing} type="submit">
                    {correction ? text.saveCorrection : text.add}
                </button>
                {correction && (
                    <Button variant="ghost" onClick={log.cancelCorrection}>
                        {text.cancelCorrection}
                    </Button>
                )}
            </div>
            <p role="status" className="text-sm text-foreground-muted">
                {log.status}
            </p>
        </form>
    );
}
