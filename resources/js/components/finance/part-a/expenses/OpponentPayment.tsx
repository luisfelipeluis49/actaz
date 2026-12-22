import { useForm } from '@inertiajs/react';

import { Unfold } from '../../../motion';
import { Button, FormField, Input, Notice, Select, useToast } from '../../../ui';
import { today } from '../../part-b/dates';
import { bind } from '../../part-b/forms/bind';
import { staying } from '../../part-b/forms/staying';
import { optionsOf, usualAccounts } from '../../part-b/ledger-types';
import { type Account, type Expense, EXPENSES_URL } from './types';

type FormProps = { expense: Expense; accounts: Account[]; onClose: () => void };

function usePayment({ expense, accounts, onClose }: FormProps) {
    const form = useForm({ account_id: String(accounts[0]?.id ?? ''), amount_brl: '', received_on: today() });
    const { notify } = useToast();
    const submit = () => {
        form.transform((data) => ({ ...data, account_id: Number(data.account_id) }));
        form.post(
            `${EXPENSES_URL}/${expense.id}/reembolso-parte-contraria`,
            staying(() => {
                notify({ tone: 'success', title: 'Reembolso da parte contrária registrado' });
                onClose();
            }),
        );
    };
    /* A refusal about the expense itself belongs to no field. */
    const { expense_id: refusal } = form.errors as Partial<Record<string, string>>;
    return { form, submit, refusal };
}

function PaymentForm(props: FormProps) {
    const { accounts, onClose } = props;
    const { form, submit, refusal } = usePayment(props);
    return (
        <form
            className="grid gap-4 sm:grid-cols-2"
            onSubmit={(event) => {
                event.preventDefault();
                submit();
            }}
        >
            {refusal && (
                <Notice tone="danger" role="alert" className="sm:col-span-2">
                    {refusal}
                </Notice>
            )}
            <FormField label="Valor (R$)" error={form.errors.amount_brl}>
                <Input inputMode="decimal" placeholder="0,00" {...bind(form, 'amount_brl')} required />
            </FormField>
            <FormField label="Recebido em" error={form.errors.received_on}>
                <Input type="date" {...bind(form, 'received_on')} required />
            </FormField>
            <FormField label="Conta de entrada" error={form.errors.account_id} className="sm:col-span-2">
                <Select {...bind(form, 'account_id')} options={optionsOf(accounts)} required />
            </FormField>
            <div className="flex justify-end gap-2 sm:col-span-2">
                <Button size="sm" variant="ghost" onClick={onClose}>
                    Cancelar
                </Button>
                <Button size="sm" type="submit" loading={form.processing} disabled={accounts.length === 0}>
                    Registrar pagamento
                </Button>
            </div>
        </form>
    );
}

/** Money that comes from the opposing party: the button turns into its short form. */
export function OpponentPayment({ expense, accounts }: { expense: Expense; accounts: Account[] }) {
    const active = usualAccounts(accounts);
    return (
        <Unfold
            label="Pagamento da parte contrária"
            className="rounded-card border border-border bg-surface"
            trigger={(props) => (
                <Button {...props} size="sm" variant="secondary">
                    Registrar pagamento da parte contrária
                </Button>
            )}
        >
            {(close) => <PaymentForm expense={expense} accounts={active} onClose={close} />}
        </Unfold>
    );
}
