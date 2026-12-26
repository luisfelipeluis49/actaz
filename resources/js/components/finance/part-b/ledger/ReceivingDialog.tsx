import { useForm } from '@inertiajs/react';

import { invoiceDocumentText as text } from '../../../../i18n/invoice-document';
import { FormField, Input } from '../../../ui';
import { accountNumberInput } from '../account-number';
import { bind } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { LEDGER_URL, type LedgerAccount } from '../ledger-types';

type ReceivingDialogProps = { account: LedgerAccount; pixKey: string | null | undefined; onClose: () => void };

function useReceiving({ account, pixKey, onClose }: ReceivingDialogProps) {
    const form = useForm({
        bank_code: account.bank_code ?? '',
        branch: account.branch ?? '',
        account_number: '',
        pix_key: pixKey ?? '',
        shown_on_invoices: account.shown_on_invoices,
    });
    const submit = () =>
        form.put(`${LEDGER_URL}/contas/${account.id}/recebimento`, { preserveScroll: true, onSuccess: onClose });
    return { form, submit };
}

type ReceivingForm = ReturnType<typeof useReceiving>['form'];

/** The stored number never comes back to a form: an empty field keeps it. */
function NumberField({ form, account }: { form: ReceivingForm; account: LedgerAccount }) {
    return (
        <FormField
            label={text.accountNumber}
            hint={
                account.account_number_present ? text.keepNumber(account.account_number_last4) : text.accountNumberHint
            }
            error={form.errors.account_number}
            className={WIDE}
        >
            <Input
                autoComplete="off"
                maxLength={80}
                value={form.data.account_number}
                onChange={(event) => form.setData('account_number', accountNumberInput(event.target.value))}
            />
        </FormField>
    );
}

function ShowOnInvoices({ form }: { form: ReceivingForm }) {
    const error = form.errors.shown_on_invoices;
    return (
        <div className={WIDE}>
            <label className="flex min-h-11 items-center gap-3 text-sm font-medium text-foreground">
                <input
                    type="checkbox"
                    className="ax-focus-ring size-5 accent-primary"
                    checked={form.data.shown_on_invoices}
                    aria-invalid={Boolean(error) || undefined}
                    onChange={(event) => form.setData('shown_on_invoices', event.target.checked)}
                />
                {text.show}
            </label>
            <p className="text-sm text-foreground-muted">{text.showHint}</p>
            {error && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}

/** Where the clients of the firm pay: the bank account and the PIX key that its invoices show. */
export function ReceivingDialog(props: ReceivingDialogProps) {
    const { account, onClose } = props;
    const { form, submit } = useReceiving(props);
    const { data, errors, setData } = form;
    // The switch is no text, so `bind` gets the form without it.
    const texts = {
        data: { bank_code: data.bank_code, branch: data.branch, pix_key: data.pix_key },
        setData: (field: 'bank_code' | 'branch' | 'pix_key', value: string) => setData(field, value),
    };
    return (
        <FormDialog
            title={text.receivingTitle(account.name)}
            description={text.receivingIntro}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel={text.saveReceiving}
        >
            <FormField
                label={text.pixKey}
                hint={props.pixKey === null ? text.lostPixKey : text.pixKeyHint}
                error={errors.pix_key}
                className={WIDE}
            >
                <Input maxLength={80} autoComplete="off" {...bind(texts, 'pix_key')} />
            </FormField>
            <FormField label={text.bankCode} error={errors.bank_code}>
                <Input maxLength={12} inputMode="numeric" {...bind(texts, 'bank_code')} />
            </FormField>
            <FormField label={text.branch} error={errors.branch}>
                <Input maxLength={30} {...bind(texts, 'branch')} />
            </FormField>
            <NumberField form={form} account={account} />
            <ShowOnInvoices form={form} />
        </FormDialog>
    );
}
