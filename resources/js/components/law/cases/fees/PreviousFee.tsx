import { Form } from '@inertiajs/react';

import { Button, FormField, Select } from '@/components/ui';

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { formatFinanceCents as money } from '../../../../i18n/finance-money';
import { type Agreement, kinds } from './types';
import { bigControl, FormErrors, WarningNote } from './ui';

/** Whether a new fee takes the place of the one before it or comes on top. Nobody guesses it (#519). */
export function PreviousFeeField({ wide }: { wide?: boolean }) {
    return (
        <FormField label={text.previousFee} hint={text.previousFeeHint} className={wide ? 'sm:col-span-2' : undefined}>
            <Select name="previous_fee" required defaultValue="" className={bigControl}>
                <option value="" disabled>
                    {text.previousFeeRequired}
                </option>
                <option value="substitui">{text.replaces}</option>
                <option value="soma">{text.adds}</option>
            </Select>
        </FormField>
    );
}

type FormProps = { caseId: number; agreement: Agreement; canManage: boolean };

/** The same question for a version that was saved before it was asked. */
export function PreviousFeeForm({ caseId, agreement, canManage }: FormProps) {
    const value = agreement.amount_cents ? money(agreement.amount_cents) : (kinds[agreement.fee_kind] ?? '');
    return (
        <WarningNote>
            <p>{text.unanswered(agreement.version, value)}</p>
            {canManage && (
                <Form
                    action={`/erp/juridico/cases/${caseId}/honorarios/acordos/${agreement.id}/valor-anterior`}
                    method="put"
                    options={{ preserveScroll: true }}
                    className="mt-3 grid gap-3"
                >
                    {({ errors, processing }) => (
                        <>
                            <PreviousFeeField />
                            <FormErrors errors={errors} />
                            <Button type="submit" className="justify-self-start" disabled={processing}>
                                {text.saveEvent}
                            </Button>
                        </>
                    )}
                </Form>
            )}
        </WarningNote>
    );
}
