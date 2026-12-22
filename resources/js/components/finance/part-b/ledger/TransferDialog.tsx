import { type InertiaFormProps, useForm } from '@inertiajs/react';

import { FormField, Input, Select } from '../../../ui';
import { monthName, today } from '../dates';
import { bind, bindMonth } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { MoreOptions } from '../forms/MoreOptions';
import { money } from '../money';
import { LEDGER_URL, type LedgerAccount, optionsOf, usualAccounts } from '../ledger-types';

type TransferData = {
    from_account_id: string;
    to_account_id: string;
    amount_brl: string;
    occurred_on: string;
    competence_month: string;
    description: string;
};
type TransferForm = InertiaFormProps<TransferData>;

function useTransfer(accounts: LedgerAccount[], onSaved: () => void) {
    const [first, second] = accounts;
    const form = useForm<TransferData>({
        from_account_id: String(first?.id ?? ''),
        to_account_id: String(second?.id ?? ''),
        amount_brl: '',
        occurred_on: today(),
        competence_month: `${today().slice(0, 7)}-01`,
        description: '',
    });
    const submit = () => {
        form.transform((data) => ({
            ...data,
            from_account_id: Number(data.from_account_id),
            to_account_id: Number(data.to_account_id),
        }));
        form.post(`${LEDGER_URL}/transferencias`, { preserveScroll: true, onSuccess: onSaved });
    };
    return { form, submit };
}

/** Choosing on one side the account that is on the other makes them trade places. */
function Accounts({ form, accounts }: { form: TransferForm; accounts: LedgerAccount[] }) {
    const { data, errors } = form;
    const balance = accounts.find(({ id }) => String(id) === data.from_account_id)?.balance_cents;
    const choose = (from: string, to: string) => form.setData({ ...data, from_account_id: from, to_account_id: to });
    const { from_account_id: from, to_account_id: to } = data;
    return (
        <>
            <FormField
                label="De"
                hint={balance === undefined ? undefined : `Saldo: ${money(balance)}`}
                error={errors.from_account_id}
            >
                <Select
                    value={from}
                    onChange={({ target }) => choose(target.value, target.value === to ? from : to)}
                    options={optionsOf(accounts)}
                    required
                />
            </FormField>
            <FormField label="Para" error={errors.to_account_id}>
                <Select
                    value={to}
                    onChange={({ target }) => choose(target.value === from ? to : from, target.value)}
                    options={optionsOf(accounts)}
                    required
                />
            </FormField>
        </>
    );
}

type TransferProps = { accounts: LedgerAccount[]; onClose: () => void; onSaved: () => void };

export function TransferDialog({ accounts, onClose, onSaved }: TransferProps) {
    const active = usualAccounts(accounts);
    const { form, submit } = useTransfer(active, onSaved);
    const { errors, data } = form;
    return (
        <FormDialog
            title="Transferir entre contas"
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Transferir"
        >
            <Accounts form={form} accounts={active} />
            <FormField label="Valor (R$)" error={errors.amount_brl}>
                <Input inputMode="decimal" placeholder="0,00" {...bind(form, 'amount_brl')} required />
            </FormField>
            <FormField label="Data" error={errors.occurred_on}>
                <Input type="date" {...bind(form, 'occurred_on')} required />
            </FormField>
            <FormField label="Descrição" error={errors.description} className={WIDE}>
                <Input maxLength={140} {...bind(form, 'description')} required />
            </FormField>
            <MoreOptions
                fields={['competence_month']}
                errors={errors}
                summary={data.competence_month && `Competência ${monthName(data.competence_month, today())}`}
            >
                <FormField label="Mês de competência" error={errors.competence_month}>
                    <Input type="month" {...bindMonth(form, 'competence_month')} required />
                </FormField>
            </MoreOptions>
        </FormDialog>
    );
}
