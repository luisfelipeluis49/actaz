import { Form } from '@inertiajs/react';

import { Button, FormField, Select } from '@/components/ui';

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { formatFinanceCents as money } from '../../../../i18n/finance-money';
import { type Agreement, kinds } from './types';
import { bigControl, FormErrors, WarningNote } from './ui';

type FeeBefore = {
    /** A fixed price after a fixed one: what was charged counts for the new one when it takes its place. */
    bothFixed: boolean;
    /** The cents charged of the fixed fee before, when there are any. */
    charged: string | null;
};

const hintOf = ({ bothFixed, charged }: FeeBefore) =>
    bothFixed ? text.previousFixedHint(charged && money(charged)) : text.previousFeeHint;

export const isFixed = (kind: string) => kind === 'contratual_fixo';

/** Whether a new fee takes the place of the one before it or comes on top. Nobody guesses it (#519). */
export function PreviousFeeField({ wide, ...before }: FeeBefore & { wide?: boolean }) {
    return (
        <FormField label={text.previousFee} hint={hintOf(before)} className={wide ? 'sm:col-span-2' : undefined}>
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

type FormProps = FeeBefore & { caseId: number; agreement: Agreement; canManage: boolean };

/** The same question for a version that was saved before it was asked. */
export function PreviousFeeForm({ caseId, agreement, canManage, ...before }: FormProps) {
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
                            <PreviousFeeField {...before} />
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
