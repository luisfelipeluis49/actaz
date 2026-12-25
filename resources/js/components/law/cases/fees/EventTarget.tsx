import { Form } from '@inertiajs/react';
import type { ChangeEvent } from 'react';

import { Button, FormField, Select } from '@/components/ui';

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { formatFinanceCents as money } from '../../../../i18n/finance-money';
import FormFromButton, { FormEnd } from '../FormFromButton';
import type { FeeSource } from './billing-plan';
import { datePt, type FeeEventRecord } from './types';
import { bigControl, FormErrors, WarningNote } from './ui';

type FieldProps = {
    sources: FeeSource[];
    /** For a form that keeps the answer itself. */
    value?: string;
    onChange?: (target: string) => void;
    error?: string;
};

/** The open months and instalments that an amount charged beside the invoices can stand for (#519). */
export function EventTargetField({ sources, value, onChange, error }: FieldProps) {
    const kept = onChange && {
        value,
        onChange: (event: ChangeEvent<HTMLSelectElement>) => onChange(event.target.value),
    };
    return (
        <FormField label={text.eventTarget} hint={text.eventTargetHint} error={error} className="sm:col-span-2">
            <Select name="fee_target" required className={bigControl} {...(kept ?? { defaultValue: '' })}>
                <option value="" disabled>
                    {text.eventTargetRequired}
                </option>
                {sources.map(({ target, description, amount_cents: cents, due_on: due }) => (
                    <option key={target} value={target}>
                        {text.eventTargetOption(description, money(cents), due && datePt(due))}
                    </option>
                ))}
                <option value="nenhum">{text.eventApart}</option>
            </Select>
        </FormField>
    );
}

type TargetProps = { caseId: number; event: FeeEventRecord; sources: FeeSource[]; canManage: boolean };

function TargetForm({ caseId, event, sources, close }: Omit<TargetProps, 'canManage'> & { close: () => void }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/honorarios/eventos/${event.id}/referencia`}
            method="put"
            options={{ preserveScroll: true }}
            onSuccess={close}
            className="grid gap-3"
        >
            {({ errors, processing }) => (
                <>
                    <EventTargetField sources={sources} />
                    <FormErrors errors={errors} />
                    <FormEnd onCancel={close}>
                        <Button type="submit" size="sm" disabled={processing}>
                            {text.saveEvent}
                        </Button>
                    </FormEnd>
                </>
            )}
        </Form>
    );
}

/** What a contractual event stands for, or that nobody said it yet, and the way to say it. */
export function EventTarget(props: TargetProps) {
    const { event, canManage } = props;
    if (event.event_kind !== 'contratual' || event.stage === 'cancelado') return null;
    const said = event.fee_target ? (
        <p className="text-foreground">{text.eventTargetIs(event.fee_target)}</p>
    ) : (
        <WarningNote>{text.eventTargetMissing}</WarningNote>
    );
    if (!canManage) return <div className="mt-3 text-sm">{said}</div>;
    return (
        <FormFromButton
            className="mt-3"
            button={event.fee_target ? text.changeEvent : text.answerEvent}
            form={(close) => <TargetForm {...props} close={close} />}
        >
            {said}
        </FormFromButton>
    );
}
