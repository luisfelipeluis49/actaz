import { router } from '@inertiajs/react';

import { financeText as text } from '../../../../i18n/finance';
import { invoiceDocumentText } from '../../../../i18n/invoice-document';
import {
    Badge,
    Button,
    EmptyState,
    Menu,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    useConfirm,
} from '../../../ui';
import { shortDate } from '../dates';
import { BankIcon } from '../icons';
import { money } from '../money';
import { LEDGER_URL, type LedgerAccount } from '../ledger-types';

type AccountsProps = {
    accounts: LedgerAccount[];
    canManage: boolean;
    isAdministrator: boolean;
    onEntries: (id: number) => void;
    onCreate?: () => void;
    onReceive: (id: number) => void;
};

/** The number is stored encrypted; only its last four digits ever reach the screen. */
function numberOf({ branch, account_number_present: known, account_number_last4: last }: LedgerAccount): string {
    const number = known && (last ? `•••• ${last}` : '••••');
    return [branch && `Ag. ${branch}`, number].filter(Boolean).join(' · ') || '—';
}

function useAccountState() {
    const confirm = useConfirm();
    const options = { preserveScroll: true };
    const deactivate = async ({ id, name }: LedgerAccount) => {
        const agreed = await confirm({
            title: `Desativar ${name}?`,
            description:
                'A conta deixa de aparecer em novos lançamentos. O histórico continua, e só um administrador pode reativar.',
            confirmLabel: 'Desativar conta',
            tone: 'danger',
        });
        if (agreed) router.patch(`${LEDGER_URL}/contas/${id}`, {}, options);
    };
    const activate = ({ id }: LedgerAccount) => router.post(`${LEDGER_URL}/contas/${id}/reativar`, {}, options);
    return { deactivate, activate };
}

type RowProps = Omit<AccountsProps, 'accounts' | 'onCreate'> & { account: LedgerAccount };

function AccountMenu({ account, canManage, isAdministrator, onEntries, onReceive }: RowProps) {
    const { deactivate, activate } = useAccountState();
    const { id, active, kind } = account;
    const receiving = { label: invoiceDocumentText.receivingAction, onSelect: () => onReceive(id) };
    return (
        <Menu
            label={`Ações de ${account.name}`}
            items={[
                { label: 'Ver lançamentos', onSelect: () => onEntries(id) },
                isAdministrator && active && kind === 'banco' && receiving,
                canManage && active && { label: 'Desativar', onSelect: () => void deactivate(account) },
                isAdministrator && !active && { label: 'Reativar', onSelect: () => activate(account) },
            ]}
        />
    );
}

function AccountRow({ account, ...actions }: RowProps) {
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left align-middle font-normal">
                <p className="font-medium">{account.name}</p>
                <p className="mt-0.5 text-xs text-foreground-muted">
                    {text.accountKinds[account.kind] ?? account.kind}
                </p>
            </th>
            <TableCell className="text-foreground-muted tabular-nums">{numberOf(account)}</TableCell>
            <TableCell className="text-foreground-muted tabular-nums">{shortDate(account.opened_on)}</TableCell>
            <TableCell>
                <Badge tone={account.active ? 'success' : 'neutral'}>{account.active ? 'Ativa' : 'Inativa'}</Badge>
                {account.shown_on_invoices && (
                    <p className="mt-1 text-xs text-foreground-muted">{invoiceDocumentText.onInvoices}</p>
                )}
            </TableCell>
            <TableCell className="text-right font-medium whitespace-nowrap tabular-nums">
                {money(account.balance_cents)}
            </TableCell>
            <TableCell className="py-2 text-right">
                <AccountMenu account={account} {...actions} />
            </TableCell>
        </TableRow>
    );
}

export function AccountsPanel({ accounts, onCreate, ...actions }: AccountsProps) {
    if (accounts.length === 0) {
        return (
            <EmptyState
                icon={<BankIcon />}
                title="Nenhuma conta"
                action={onCreate && <Button onClick={onCreate}>Nova conta</Button>}
            >
                Cadastre o banco e o caixa do escritório para acompanhar os saldos.
            </EmptyState>
        );
    }
    return (
        <Table caption="Contas: número, situação e saldo" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Conta</TableHeaderCell>
                    <TableHeaderCell>Agência e final</TableHeaderCell>
                    <TableHeaderCell>Aberta em</TableHeaderCell>
                    <TableHeaderCell>Situação</TableHeaderCell>
                    <TableHeaderCell className="text-right">Saldo</TableHeaderCell>
                    <TableHeaderCell>
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {accounts.map((account) => (
                    <AccountRow key={account.id} account={account} {...actions} />
                ))}
            </TableBody>
        </Table>
    );
}
