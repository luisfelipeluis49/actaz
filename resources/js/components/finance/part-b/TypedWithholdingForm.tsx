import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Button, FormField, Input } from '../../ui';
import type { TypedField } from './invoicing-types';
import { centsInput } from './money';

type Props = { invoiceId: number; field: TypedField; cents: string | null };

/**
 * The federal tax that ActaZ does not calculate, on a draft. No amount or rate is ever suggested, not even as a
 * placeholder, and empty is not the same as zero. The server reads the text.
 */
export function TypedWithholdingForm({ invoiceId, field, cents }: Props) {
    const form = useForm({ typed_withheld_brl: cents === null ? '' : centsInput(cents) });
    const { label, hint } = text.typedWithholding.fields[field];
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
            <FormField label={label} hint={hint} error={form.errors.typed_withheld_brl}>
                <Input
                    inputMode="decimal"
                    autoComplete="off"
                    value={form.data.typed_withheld_brl}
                    onChange={(event) => form.setData('typed_withheld_brl', event.target.value)}
                />
            </FormField>
            <Button
                type="submit"
                size="sm"
                variant="secondary"
                className="justify-self-start"
                disabled={form.processing}
            >
                {text.typedWithholding.save}
            </Button>
        </form>
    );
}
