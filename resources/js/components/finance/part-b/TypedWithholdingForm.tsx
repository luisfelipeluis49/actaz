import { useForm } from '@inertiajs/react';
import { type FormEvent, type Ref, useEffect } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Button, FormField, Input } from '../../ui';
import type { TypedField } from './invoicing-types';
import { centsInput } from './money';

const SaveButton = ({ disabled }: { disabled: boolean }) => (
    <Button type="submit" size="sm" variant="secondary" className="justify-self-start" disabled={disabled}>
        {text.typedWithholding.save}
    </Button>
);

type Props = {
    invoiceId: number;
    field: TypedField;
    cents: string | null;
    inputRef: Ref<HTMLInputElement>;
    /** Told whether the text differs from the saved amount, also when another tab saved a new one. Must be stable. */
    onUnsaved: (unsaved: boolean) => void;
    /** Why the invoice was not issued, when the text is not saved. */
    stopped: string | undefined;
};

/** The text of the field, what the server said about it, and how it is saved. */
function useTypedAmount(invoiceId: number, field: TypedField, saved: string) {
    const form = useForm({ typed_withheld_brl: saved });
    function change(value: string) {
        // What the server said was about the old text.
        form.clearErrors('typed_withheld_brl');
        form.setData('typed_withheld_brl', value);
    }
    function submit(event: FormEvent) {
        event.preventDefault();
        // What the label says now: the server refuses the amount when it would stand for other taxes.
        form.transform((data) => ({ ...data, typed_withheld_kind: field }));
        form.patch(`/erp/financeiro/faturamento/${invoiceId}/retencao-digitada`, {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return {
        value: form.data.typed_withheld_brl,
        refused: form.errors.typed_withheld_brl,
        saving: form.processing,
        change,
        submit,
    };
}

/**
 * The federal tax that ActaZ does not calculate, on a draft. No amount is ever calculated or filled in, not even as a
 * placeholder, and empty is not the same as zero. The server reads the text.
 */
export function TypedWithholdingForm({ invoiceId, field, cents, inputRef, onUnsaved, stopped }: Props) {
    const saved = cents === null ? '' : centsInput(cents);
    const { value, refused, saving, change, submit } = useTypedAmount(invoiceId, field, saved);
    const { label, hint } = text.typedWithholding.fields[field];
    const unsaved = value.trim() !== saved;
    useEffect(() => {
        onUnsaved(unsaved);
        // A field that goes away must not hold the invoice back.
        return () => onUnsaved(false);
    }, [unsaved, onUnsaved]);
    return (
        <form
            aria-label={text.typedWithholding.formLabel}
            className="grid gap-2 rounded-control border border-border bg-surface-subtle p-3"
            onSubmit={submit}
        >
            <FormField label={label} hint={hint} error={refused ?? stopped}>
                <Input
                    ref={inputRef}
                    inputMode="decimal"
                    autoComplete="off"
                    value={value}
                    onChange={(event) => change(event.target.value)}
                />
            </FormField>
            <SaveButton disabled={saving} />
        </form>
    );
}
