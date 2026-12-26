import { Form } from '@inertiajs/react';
import { useState } from 'react';

import { Button, FormField, Select } from '@/components/ui';

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { formatFinanceCents as money } from '../../../../i18n/finance-money';
import { checkboxClass } from '../CheckLine';
import { type Agreement, kinds, type StandingFee } from './types';
import { bigControl, FormErrors, WarningNote } from './ui';

type FeeBefore = {
    /** A fixed price after a fixed one: what was charged counts for the new one when it takes its place. */
    bothFixed: boolean;
    /** The cents charged of the fixed fee before, when there are any. */
    charged: string | null;
    /** The fees that the new one can take the place of. With more than one, the person says which. */
    standing: StandingFee[];
};

function hintOf({ bothFixed, charged, standing }: FeeBefore) {
    if (standing.length > 1) return text.previousSeveralHint;
    return bothFixed ? text.previousFixedHint(charged && money(charged)) : text.previousFeeHint;
}

function standingFeeText(fee: StandingFee) {
    const kind = kinds[fee.fee_kind] ?? fee.fee_kind;
    const percent = fee.success_bps === null ? null : `${(fee.success_bps / 100).toLocaleString('pt-BR')}%`;
    const value = fee.amount_cents ? money(fee.amount_cents) : percent;
    return [value ? `${kind}, ${value}` : kind, text.ofVersions(fee.versions), fee.client && `de ${fee.client}`]
        .filter(Boolean)
        .join(' · ');
}

/** Which of the fees in force end. None is ticked before the person does it. */
function ReplacedFees({ bothFixed, charged, standing }: FeeBefore) {
    return (
        <fieldset className="grid gap-1 sm:col-span-2" aria-describedby="replaced-fees-hint">
            <legend className="text-sm font-medium text-foreground">{text.replacedFees}</legend>
            <p id="replaced-fees-hint" className="text-sm text-foreground-muted">
                {text.replacedFeesHint}
                {bothFixed && charged && ` ${text.replacedFixedHint(money(charged))}`}
            </p>
            {standing.map((fee) => (
                <label key={fee.id} className="flex min-h-12 items-center gap-2.5 text-sm text-foreground">
                    <input type="checkbox" name="replaced_versions[]" value={fee.id} className={checkboxClass} />
                    {standingFeeText(fee)}
                </label>
            ))}
        </fieldset>
    );
}

export const isFixed = (kind: string) => kind === 'contratual_fixo';

/** Whether a new fee takes the place of the one before it or comes on top. Nobody guesses it (#519). */
export function PreviousFeeField({ wide, ...before }: FeeBefore & { wide?: boolean }) {
    const [answer, setAnswer] = useState('');
    const several = before.standing.length > 1;
    return (
        <>
            <FormField label={text.previousFee} hint={hintOf(before)} className={wide ? 'sm:col-span-2' : undefined}>
                <Select
                    name="previous_fee"
                    required
                    value={answer}
                    onChange={(event) => setAnswer(event.target.value)}
                    className={bigControl}
                >
                    <option value="" disabled>
                        {text.previousFeeRequired}
                    </option>
                    <option value="substitui">{several ? text.replacesSome : text.replaces}</option>
                    <option value="soma">{several ? text.addsToAll : text.adds}</option>
                </Select>
            </FormField>
            {several && answer === 'substitui' && <ReplacedFees {...before} />}
        </>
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
