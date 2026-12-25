import { type InertiaFormProps, useForm } from '@inertiajs/react';

import { financeText as text } from '../../../../i18n/finance';
import { Reveal } from '../../../motion';
import { FormField, Input, Select } from '../../../ui';
import { accountNumberInput } from '../account-number';
import { today } from '../dates';
import { bind } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { LEDGER_URL } from '../ledger-types';

type AccountData = {
    kind: string;
    name: string;
    bank_code: string;
    branch: string;
    account_number: string;
    opening_balance_brl: string;
    opened_on: string;
};
type AccountForm = InertiaFormProps<AccountData>;

const KINDS = Object.entries(text.accountKinds).map(([value, label]) => ({ value, label }));
const NO_BANK = { bank_code: '', branch: '', account_number: '' };

function useNewAccount(onSaved: () => void) {
    const form = useForm<AccountData>({
        kind: 'banco',
        name: '',
        ...NO_BANK,
        opening_balance_brl: '0,00',
        opened_on: today(),
    });
    const submit = () => {
        form.transform((data) => (data.kind === 'caixa' ? { ...data, ...NO_BANK } : data));
        form.post(`${LEDGER_URL}/contas`, { preserveScroll: true, onSuccess: onSaved });
    };
    return { form, submit };
}

/** Cash has no bank behind it. */
function BankFields({ form }: { form: AccountForm }) {
    const { errors, data } = form;
    if (data.kind === 'caixa') return null;
    return (
        <Reveal className={`${WIDE} grid gap-4 sm:grid-cols-2`}>
            <FormField label="Código do banco" error={errors.bank_code}>
                <Input {...bind(form, 'bank_code')} />
            </FormField>
            <FormField label="Agência" error={errors.branch}>
                <Input {...bind(form, 'branch')} />
            </FormField>
            <FormField
                label="Número da conta"
                hint={text.accountNumberNotice}
                error={errors.account_number}
                className={WIDE}
            >
                <Input
                    autoComplete="off"
                    maxLength={80}
                    value={data.account_number}
                    onChange={(event) => form.setData('account_number', accountNumberInput(event.target.value))}
                />
            </FormField>
        </Reveal>
    );
}

export function NewAccountDialog({ onClose, onSaved }: { onClose: () => void; onSaved: () => void }) {
    const { form, submit } = useNewAccount(onSaved);
    const { errors } = form;
    return (
        <FormDialog title="Nova conta" form={form} onSubmit={submit} onClose={onClose} submitLabel="Cadastrar conta">
            <FormField label="Nome da conta" error={errors.name}>
                <Input maxLength={100} {...bind(form, 'name')} required />
            </FormField>
            <FormField label="Tipo" error={errors.kind}>
                <Select {...bind(form, 'kind')} options={KINDS} />
            </FormField>
            <BankFields form={form} />
            <FormField label="Saldo inicial (R$)" error={errors.opening_balance_brl}>
                <Input inputMode="decimal" {...bind(form, 'opening_balance_brl')} required />
            </FormField>
            <FormField label="Data de abertura" error={errors.opened_on}>
                <Input type="date" {...bind(form, 'opened_on')} required />
            </FormField>
        </FormDialog>
    );
}
