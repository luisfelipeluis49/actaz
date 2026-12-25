import { formatTimestampBR } from '../../../i18n/cases';
import { interactionDirections, interactionKinds, interactionText as text } from '../../../i18n/crm-contact';
import { Reveal } from '../../motion';
import { Button, Dialog, FormField, Input, Select, Textarea } from '../../ui';
import { ChoiceField } from '../ChoiceField';
import { interactionAuthor, type Kind, type OpportunityOption } from './interactions';
import { INTERACTION_FORM, type InteractionLog, type InteractionLogForm, isScheduling } from './useInteractionLog';

export type InteractionFormProps = {
    log: InteractionLog;
    opportunities: OpportunityOption[];
    /** Without it only administrative contacts may be logged. */
    legalAccess: boolean;
    requireOpportunity: boolean;
};

const ADMINISTRATIVE: Kind[] = ['ligacao', 'email', 'agendamento', 'documentos'];
const kinds = Object.keys(interactionKinds) as Kind[];
const directions = Object.entries(interactionDirections).map(([value, label]) => ({
    value: value as keyof typeof interactionDirections,
    label,
}));

function KindField({ form, legalAccess }: { form: InteractionLogForm; legalAccess: boolean }) {
    const offered = kinds.filter((kind) => legalAccess || ADMINISTRATIVE.includes(kind));
    const choose = (kind: Kind) => {
        const outboundOnly = !legalAccess && (kind === 'email' || kind === 'ligacao');
        const usual = kind === 'nota' ? 'interna' : form.data.direction;
        form.setData({
            ...form.data,
            kind,
            direction: outboundOnly ? 'saida' : usual,
            for_scheduling: outboundOnly,
        });
    };
    return (
        <ChoiceField
            label={text.kind}
            name="kind"
            value={form.data.kind}
            choices={offered.map((kind) => ({ value: kind, label: interactionKinds[kind], icon: kind }))}
            onChange={choose}
            error={form.errors.kind}
        />
    );
}

function DirectionField({ form, legalAccess }: { form: InteractionLogForm; legalAccess: boolean }) {
    const outboundOnly = !legalAccess && (form.data.kind === 'email' || form.data.kind === 'ligacao');
    return (
        <ChoiceField
            label={text.direction}
            name="direction"
            value={form.data.direction}
            choices={directions.filter(({ value }) => !outboundOnly || value === 'saida')}
            onChange={(direction) => form.setData('direction', direction)}
            error={form.errors.direction}
        />
    );
}

function WhenField({ form }: { form: InteractionLogForm }) {
    return (
        <FormField
            id="interaction-when"
            label={text.when}
            hint={text.whenHint}
            error={form.errors.occurred_at}
            required
        >
            <Input
                type="datetime-local"
                value={form.data.occurred_at}
                onChange={(event) => form.setData('occurred_at', event.target.value)}
            />
        </FormField>
    );
}

function SummaryField({ form }: { form: InteractionLogForm }) {
    return (
        <FormField
            id="interaction-summary"
            label={text.summary}
            hint={text.privacy}
            error={form.errors.summary}
            required
        >
            <Textarea
                rows={3}
                maxLength={2000}
                value={form.data.summary}
                onChange={(event) => form.setData('summary', event.target.value)}
            />
        </FormField>
    );
}

function OpportunityField({ log, opportunities, requireOpportunity }: Omit<InteractionFormProps, 'legalAccess'>) {
    const { form } = log;
    if (opportunities.length === 0) return null;
    return (
        <FormField
            id="interaction-opportunity"
            label={requireOpportunity ? text.opportunityRequired : text.opportunity}
            error={form.errors.opportunity_id}
            required={requireOpportunity}
        >
            <Select
                value={form.data.opportunity_id}
                placeholder={requireOpportunity ? 'Selecione…' : text.noOpportunity}
                options={opportunities.map(({ id, title }) => ({ value: String(id), label: title }))}
                onChange={(event) => form.setData('opportunity_id', event.target.value)}
            />
        </FormField>
    );
}

function SchedulingField({ form }: { form: InteractionLogForm }) {
    return (
        <Reveal>
            <label className="flex w-fit cursor-pointer items-center gap-2 text-sm text-foreground">
                <input
                    type="checkbox"
                    className="ax-focus-ring size-4 accent-primary"
                    checked={form.data.for_scheduling}
                    onChange={(event) => form.setData('for_scheduling', event.target.checked)}
                />
                {text.scheduling}
            </label>
        </Reveal>
    );
}

function NewEntryFields(props: InteractionFormProps) {
    const { log, legalAccess } = props;
    const { form } = log;
    return (
        <>
            {!legalAccess && <p className="text-sm text-foreground-muted">{text.administrative}</p>}
            <KindField form={form} legalAccess={legalAccess} />
            <div className="flex flex-wrap items-start gap-x-6 gap-y-4">
                <DirectionField form={form} legalAccess={legalAccess} />
                <WhenField form={form} />
            </div>
            {isScheduling(form.data) && legalAccess && <SchedulingField form={form} />}
            <SummaryField form={form} />
            <OpportunityField {...props} />
        </>
    );
}

/** A correction keeps the kind, the direction and the opportunity of the original. */
function CorrectionFields({ form }: { form: InteractionLogForm }) {
    return (
        <>
            <p className="text-sm text-foreground-muted">{text.correctionHelp}</p>
            {form.errors.corrects_interaction_id && (
                <p data-error-summary tabIndex={-1} role="alert" className="text-sm font-medium text-danger">
                    {form.errors.corrects_interaction_id}
                </p>
            )}
            <WhenField form={form} />
            <SummaryField form={form} />
        </>
    );
}

/** The fields without buttons: the place that holds the form brings them. */
export function InteractionForm(props: InteractionFormProps) {
    const { log } = props;
    return (
        <form
            id={INTERACTION_FORM}
            onSubmit={log.submit}
            aria-label={log.correction ? text.saveCorrection : text.add}
            className="space-y-4"
        >
            {log.correction ? <CorrectionFields form={log.form} /> : <NewEntryFields {...props} />}
        </form>
    );
}

export function InteractionButtons({ log, size }: { log: InteractionLog; size?: 'sm' }) {
    return (
        <>
            <Button variant={size ? 'ghost' : 'secondary'} size={size} onClick={log.close}>
                {text.cancel}
            </Button>
            <Button type="submit" form={INTERACTION_FORM} size={size} loading={log.form.processing}>
                {log.correction ? text.saveCorrection : text.add}
            </Button>
        </>
    );
}

/** The form as a task of its own: from the page's button, from a follow-up, or to correct an entry. */
export function InteractionDialog(props: InteractionFormProps) {
    const { log } = props;
    const { correction } = log;
    const original = correction && [
        interactionKinds[correction.kind],
        formatTimestampBR(correction.occurred_at),
        interactionAuthor(correction),
    ];
    return (
        <Dialog
            open={log.place === 'dialog'}
            onClose={log.close}
            closeOnBackdrop={false}
            title={correction ? text.saveCorrection : text.add}
            description={original?.filter(Boolean).join(' · ')}
            footer={<InteractionButtons log={log} />}
        >
            <InteractionForm {...props} />
        </Dialog>
    );
}
