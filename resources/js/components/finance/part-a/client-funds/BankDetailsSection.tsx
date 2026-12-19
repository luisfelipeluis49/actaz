import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { clientFundsText as text } from '../../../../i18n/client-funds';
import { Button, Card, FormField, Input } from '../../../ui';
import { MutedText, SectionTitle } from '../shared';
import { ClientSelect } from './FundsFields';
import { type ClientFundsProps, path } from './funds-types';

function useBankDetails(props: ClientFundsProps) {
    const [bankClient, setBankClient] = useState('');
    const [bankInput, setBankInput] = useState('');
    const bankMap = new Map(props.bank_details);
    const bankForm = useForm({ details: '' });
    function submitBank(event: FormEvent) {
        event.preventDefault();
        if (!bankClient) return;
        bankForm.setData('details', bankInput);
        router.post(`${path}/clientes/${bankClient}/dados-bancarios`, { details: bankInput });
    }
    const pickClient = (value: string) => {
        setBankClient(value);
        setBankInput(bankMap.get(Number(value)) ?? '');
    };
    return { bankClient, bankInput, setBankInput, bankMap, bankForm, submitBank, pickClient };
}

/** Client bank account / PIX key used for pass-on transfers (stored encrypted). */
export function BankDetailsSection({ props }: { props: ClientFundsProps }) {
    const { bankClient, bankInput, setBankInput, bankMap, bankForm, submitBank, pickClient } = useBankDetails(props);
    return (
        <Card as="section" aria-labelledby="bank-heading" className="space-y-3 p-5">
            <SectionTitle id="bank-heading" size="lg">
                {text.bankDetails}
            </SectionTitle>
            <MutedText>{text.bankDetailsExplanation}</MutedText>
            <form onSubmit={submitBank} className="grid items-end gap-3 sm:grid-cols-[1fr_2fr_auto]">
                <ClientSelect clients={props.clients} value={bankClient} onChange={pickClient} />
                <FormField label={text.bankAccountOrPix}>
                    <Input maxLength={500} value={bankInput} onChange={(event) => setBankInput(event.target.value)} />
                </FormField>
                <Button type="submit" disabled={bankForm.processing || !bankClient}>
                    {text.save}
                </Button>
            </form>
            {bankClient && bankMap.has(Number(bankClient)) && (
                <Button
                    variant="secondary"
                    onClick={() => router.delete(`${path}/clientes/${bankClient}/dados-bancarios`)}
                >
                    {text.deleteBankDetails}
                </Button>
            )}
        </Card>
    );
}
