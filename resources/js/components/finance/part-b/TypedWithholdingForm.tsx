import { useForm } from '@inertiajs/react';
import type { FormEvent, Ref } from 'react';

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
    /** Told on each change whether the text differs from the saved amount. */
    onUnsaved: (unsaved: boolean) => void;
    /** Why the invoice was not issued, when the text is not saved. */
    stopped: string | undefined;
};

/**
 * The federal tax that ActaZ does not calculate, on a draft. No amount or rate is ever suggested, not even as a
 * placeholder, and empty is not the same as zero. The server reads the text.
 */
export function TypedWithholdingForm({ invoiceId, field, cents, inputRef, onUnsaved, stopped }: Props) {
    const saved = cents === null ? '' : centsInput(cents);
    const form = useForm({ typed_withheld_brl: saved });
    const { label, hint } = text.typedWithholding.fields[field];
    function change(typed: string) {
        form.setData('typed_withheld_brl', typed);
        onUnsaved(typed.trim() !== saved);
    }
    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch(`/erp/financeiro/faturamento/${invoiceId}/retencao-digitada`, {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <form
            aria-label={text.typedWithholding.formLabel}
            className="grid gap-2 rounded-control border border-border bg-surface-subtle p-3"
            onSubmit={submit}
        >
            <FormField label={label} hint={hint} error={stopped ?? form.errors.typed_withheld_brl}>
                <Input
                    ref={inputRef}
                    inputMode="decimal"
                    autoComplete="off"
                    value={form.data.typed_withheld_brl}
                    onChange={(event) => change(event.target.value)}
                />
            </FormField>
            <SaveButton disabled={form.processing} />
        </form>
    );
}
