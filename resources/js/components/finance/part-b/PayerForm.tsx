import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { payerText as text } from '../../../i18n/payer';
import { Button, FormField, Input, Select } from '../../ui';
import type { PayerAnswers } from './invoicing-types';

const STATE_OR_CITY = ['2', '3', '4'];

/**
 * The stored answers as the one choice of the form. An older "not a public body" did not ask about companies of the
 * Union, so it is no answer here.
 */
export function payerChoice({ public_body_level, federal_state_company }: PayerAnswers) {
    if (public_body_level !== '0') return public_body_level ?? '';
    if (federal_state_company == null) return '';
    return federal_state_company ? 'estatal_federal' : '0';
}

export const yesOrNo = (value: boolean | null | undefined) => (value == null ? '' : value ? 'sim' : 'nao');

type FieldsProps = {
    payer: string;
    agreement: string;
    onPayer: (value: string) => void;
    onAgreement: (value: string) => void;
    errors: { payer?: string; agreement?: string };
};

/** Who pays, and the agreement on CSLL when a state or a city does. */
export function PayerFields({ payer, agreement, onPayer, onAgreement, errors }: FieldsProps) {
    return (
        <>
            <FormField label={text.label} hint={text.hint} error={errors.payer}>
                <Select required value={payer} onChange={(event) => onPayer(event.target.value)}>
                    <option value="">{text.unset}</option>
                    {text.choices.map(({ value, label }) => (
                        <option key={value} value={value}>
                            {label}
                        </option>
                    ))}
                </Select>
            </FormField>
            {STATE_OR_CITY.includes(payer) && (
                <FormField label={text.agreement} hint={text.agreementHint} error={errors.agreement}>
                    <Select value={agreement} onChange={(event) => onAgreement(event.target.value)}>
                        <option value="">{text.unset}</option>
                        <option value="nao">{text.no}</option>
                        <option value="sim">{text.yes}</option>
                    </Select>
                </FormField>
            )}
        </>
    );
}

function usePayerForm(clientId: number, answers: PayerAnswers) {
    const form = useForm({
        payer: payerChoice(answers),
        csll_agreement: yesOrNo(answers.csll_agreement),
        document: '',
        // Of the data that these fields show, so it stays when the page brings newer data.
        revision: answers.revision ?? '',
    });
    // The server names the field of the note's form when it refuses the choice.
    const said: Partial<Record<string, string>> = form.errors;
    const errors = {
        payer: said.payer ?? said.public_body_level,
        agreement: said.csll_agreement,
        document: said.document,
    };
    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch(`/erp/financeiro/faturamento/clientes/${clientId}/pagador`, {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    /** An answer about one government says nothing about another one. */
    function choose(payer: string) {
        form.setData((data) => ({ ...data, payer, csll_agreement: '' }));
    }
    return { form, submit, choose, errors };
}

type Props = { clientId: number; answers: PayerAnswers };

function Fields({ payerForm, answers }: { payerForm: ReturnType<typeof usePayerForm>; answers: PayerAnswers }) {
    const { form, submit, choose, errors } = payerForm;
    return (
        <form aria-label={text.title} className="grid gap-2" onSubmit={submit}>
            <PayerFields
                payer={form.data.payer}
                agreement={form.data.csll_agreement}
                onPayer={choose}
                onAgreement={(value) => form.setData('csll_agreement', value)}
                errors={errors}
            />
            {!answers.has_cnpj && (
                <FormField label={text.document} hint={text.documentHint} error={errors.document}>
                    <Input
                        required
                        autoComplete="off"
                        value={form.data.document}
                        onChange={(event) => form.setData('document', event.target.value)}
                    />
                </FormField>
            )}
            <Button
                type="submit"
                size="sm"
                variant="secondary"
                className="justify-self-start"
                disabled={form.processing || form.data.payer === ''}
            >
                {text.save}
            </Button>
        </form>
    );
}

/**
 * Who pays a draft invoice. Open while an answer is missing, closed behind the answer after that. The form lives here,
 * because a refusal can come with newer answers that move the fields from one box to the other.
 */
export function PayerForm({ clientId, answers, missing }: Props & { missing: boolean }) {
    const payerForm = usePayerForm(clientId, answers);
    const chosen = text.choices.find(({ value }) => value === payerChoice(answers));
    const box = 'rounded-control border border-border bg-surface-subtle p-3';
    if (!chosen || missing) {
        return (
            <div className={box}>
                <Fields payerForm={payerForm} answers={answers} />
            </div>
        );
    }
    return (
        <details className={box}>
            <summary className="cursor-pointer text-sm font-medium text-primary">{text.change(chosen.label)}</summary>
            <div className="mt-2">
                <Fields payerForm={payerForm} answers={answers} />
            </div>
        </details>
    );
}
