import { type InertiaFormProps, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { financeText as text } from '../../../i18n/finance';
import {
    Badge,
    Button,
    Card,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { type LedgerAccount, money, today } from './ledger-types';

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
type Permissions = { canManage: boolean; isAdministrator: boolean };

export const formGrid = 'grid gap-4 p-5 sm:grid-cols-2 lg:grid-cols-4';
export const formHeading = 'font-semibold text-foreground sm:col-span-2 lg:col-span-4';

function maskedNumber(account: LedgerAccount) {
    if (!account.account_number_present) return '—';
    return account.account_number_last4 ? `•••• ${account.account_number_last4}` : '••••';
}

function AccountActions({ account, canManage, isAdministrator }: { account: LedgerAccount } & Permissions) {
    return (
        <>
            {canManage && account.active && (
                <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => router.patch(`/erp/financeiro/contas/${account.id}`, {})}
                >
                    {text.deactivate}
                </Button>
            )}
            {isAdministrator && !account.active && (
                <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => router.post(`/erp/financeiro/contas/${account.id}/reativar`)}
                >
                    {text.activate}
                </Button>
            )}
        </>
    );
}

function AccountRow({ account, ...permissions }: { account: LedgerAccount } & Permissions) {
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                {account.name}
            </th>
            <TableCell>{text.accountKinds[account.kind]}</TableCell>
            <TableCell className="tabular-nums">
                {account.branch ?? '—'} · {maskedNumber(account)}
            </TableCell>
            <TableCell className="tabular-nums">{money(account.balance_cents)}</TableCell>
            <TableCell>
                <Badge tone={account.active ? 'success' : 'neutral'}>
                    {account.active ? text.ui.active : text.ui.inactive}
                </Badge>
            </TableCell>
            <TableCell>
                <AccountActions account={account} {...permissions} />
            </TableCell>
        </TableRow>
    );
}

function AccountsTable({ accounts, ...permissions }: { accounts: LedgerAccount[] } & Permissions) {
    const headers = [
        text.ui.account,
        text.ui.type,
        text.ui.branchAndLast,
        text.ui.balance,
        text.ui.status,
        text.ui.action,
    ];
    return (
        <Table
            caption={text.ui.accountsCaption}
            captionHidden
            aria-label={text.ui.accountsTable}
            wrapperClassName="contain-paint"
            className="min-w-[760px]"
        >
            <TableHead>
                <tr>
                    {headers.map((label) => (
                        <TableHeaderCell key={label}>{label}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {accounts.map((account) => (
                    <AccountRow key={account.id} account={account} {...permissions} />
                ))}
            </TableBody>
        </Table>
    );
}

function IdentityFields({ form }: { form: AccountForm }) {
    return (
        <>
            <FormField label={text.ui.accountName} id="nome-da-conta" error={form.errors.name}>
                <Input value={form.data.name} onChange={(e) => form.setData('name', e.target.value)} />
            </FormField>
            <FormField label={text.ui.type} id="tipo">
                <Select value={form.data.kind} onChange={(e) => form.setData('kind', e.target.value)}>
                    <option value="banco">{text.ui.accountKindBank}</option>
                    <option value="caixa">{text.ui.cashAccount}</option>
                    <option value="transitoria_terceiros">{text.ui.thirdPartyTransit}</option>
                </Select>
            </FormField>
            <FormField label={text.ui.bankCode} id="codigo-do-banco">
                <Input value={form.data.bank_code} onChange={(e) => form.setData('bank_code', e.target.value)} />
            </FormField>
            <FormField label={text.ui.branch} id="agencia">
                <Input value={form.data.branch} onChange={(e) => form.setData('branch', e.target.value)} />
            </FormField>
        </>
    );
}

function NumberAndOpeningFields({ form }: { form: AccountForm }) {
    return (
        <>
            <FormField label={text.ui.accountNumber} id="numero-da-conta" hint={text.accountNumberNotice}>
                <Input
                    value={form.data.account_number}
                    onChange={(e) => form.setData('account_number', e.target.value)}
                />
            </FormField>
            <FormField label={text.ui.openingBalance} id="saldo-inicial">
                <Input
                    inputMode="decimal"
                    className="tabular-nums"
                    value={form.data.opening_balance_brl}
                    onChange={(e) => form.setData('opening_balance_brl', e.target.value)}
                    placeholder="0,00"
                />
            </FormField>
            <FormField label={text.ui.openedOn} id="data-de-abertura">
                <Input
                    type="date"
                    value={form.data.opened_on}
                    onChange={(e) => form.setData('opened_on', e.target.value)}
                />
            </FormField>
        </>
    );
}

function NewAccountForm() {
    const form = useForm<AccountData>({
        kind: 'banco',
        name: '',
        bank_code: '',
        branch: '',
        account_number: '',
        opening_balance_brl: '0,00',
        opened_on: today,
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/erp/financeiro/contas');
    }
    return (
        <Card>
            <form onSubmit={submit} className={formGrid}>
                <h3 className={formHeading}>{text.ui.createAccount}</h3>
                <IdentityFields form={form} />
                <NumberAndOpeningFields form={form} />
                <div className="flex items-end">
                    <Button type="submit" disabled={form.processing}>
                        {text.ui.createAccount}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

export function AccountsSection({ accounts, canManage, isAdministrator }: { accounts: LedgerAccount[] } & Permissions) {
    return (
        <section aria-labelledby="accounts-title" className="space-y-4">
            <h2 id="accounts-title" className="font-serif text-xl text-foreground">
                {text.accounts}
            </h2>
            <AccountsTable accounts={accounts} canManage={canManage} isAdministrator={isAdministrator} />
            {canManage && <NewAccountForm />}
        </section>
    );
}
