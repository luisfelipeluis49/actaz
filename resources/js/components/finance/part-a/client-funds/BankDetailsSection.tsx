import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { clientFundsText as text } from '../../../../i18n/client-funds';
import { unreadableText } from '../../../../i18n/unreadable';
import { Button, Card, FormField, Input } from '../../../ui';
import { MutedText, SectionTitle } from '../shared';
import { ClientSelect } from './FundsFields';
import { type ClientFundsProps, path } from './funds-types';

function useBankDetails(props: ClientFundsProps) {
    const [bankClient, setBankClient] = useState('');
    const [bankInput, setBankInput] = useState('');
    const bankMap = new Map(props.bank_details);
    const save = useSingleFlight();
    const removal = useSingleFlight();
    function submitBank(event: FormEvent) {
        event.preventDefault();
        if (!bankClient) return;
        const url = `${path}/clientes/${bankClient}/dados-bancarios`;
        void save.run((done) => router.post(url, { details: bankInput }, { onFinish: done }));
    }
    const remove = () =>
        void removal.run((done) => router.delete(`${path}/clientes/${bankClient}/dados-bancarios`, { onFinish: done }));
    const pickClient = (value: string) => {
        setBankClient(value);
        setBankInput(bankMap.get(Number(value)) ?? '');
    };
    const busy = { saving: save.sending, removing: removal.sending };
    return { bankClient, bankInput, setBankInput, bankMap, busy, submitBank, remove, pickClient };
}

/** Client bank account / PIX key used for pass-on transfers (stored encrypted). */
export function BankDetailsSection({ props }: { props: ClientFundsProps }) {
    const details = useBankDetails(props);
    const { bankClient, bankInput, setBankInput, bankMap, busy, submitBank, remove, pickClient } = details;
    return (
        <Card as="section" aria-labelledby="bank-heading" className="space-y-3 p-5">
            <SectionTitle id="bank-heading" size="lg">
                {text.bankDetails}
            </SectionTitle>
            <MutedText>{text.bankDetailsExplanation}</MutedText>
            <form onSubmit={submitBank} className="grid items-end gap-3 sm:grid-cols-[1fr_2fr_auto]">
                <ClientSelect clients={props.clients} value={bankClient} onChange={pickClient} />
                <FormField
                    label={text.bankAccountOrPix}
                    hint={bankMap.get(Number(bankClient)) === null ? unreadableText.replaceHint : undefined}
                >
                    <Input maxLength={500} value={bankInput} onChange={(event) => setBankInput(event.target.value)} />
                </FormField>
                <Button type="submit" disabled={busy.saving || !bankClient}>
                    {text.save}
                </Button>
            </form>
            {bankClient && bankMap.has(Number(bankClient)) && (
                <Button variant="secondary" disabled={busy.removing} onClick={remove}>
                    {text.deleteBankDetails}
                </Button>
            )}
        </Card>
    );
}
