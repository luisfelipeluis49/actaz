import { Link } from '@inertiajs/react';

import { financeText as text } from '../../../../i18n/finance';
import { impostosPtBR, TAX_SETTINGS } from '../../../../i18n/impostos';
import { Button, Menu, type MenuItem, Notice, Stat } from '../../../ui';
import { Figure, longest } from '../Figure';
import { isZero, money, sumCents } from '../money';
import { activeAccounts, isThirdParty, LEDGER_URL, type LedgerAccount } from '../ledger-types';
import type { LedgerTask } from './LedgerDialogs';

const sum = (accounts: LedgerAccount[]) => sumCents(accounts.map(({ balance_cents: cents }) => cents));

/** "R$ 89.401,00 em 2 contas". Money that belongs to clients is never added to the firm's. */
export function ledgerSummary(accounts: LedgerAccount[]): string {
    const own = accounts.filter((account) => !isThirdParty(account));
    const count = activeAccounts(own).length;
    if (count === 0) return 'Nenhuma conta ativa';
    const clients = sum(accounts.filter(isThirdParty));
    const apart = isZero(clients) ? '' : `, além de ${money(clients)} de terceiros`;
    return `${money(sum(own))} em ${count === 1 ? '1 conta' : `${count} contas`}${apart}`;
}

/** "Banco · final 1234". */
export function accountHint({ kind, account_number_last4: last, account_number_present: known }: LedgerAccount) {
    const number = last ? `final ${last}` : known && 'número protegido';
    return [text.accountKinds[kind] ?? kind, number].filter(Boolean).join(' · ');
}

export function AccountTiles({ accounts }: { accounts: LedgerAccount[] }) {
    const active = activeAccounts(accounts);
    if (active.length === 0) return null;
    const room = longest(active.map((account) => money(account.balance_cents)));
    return (
        <section
            aria-label="Saldos das contas"
            className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(15.5rem,1fr))]"
        >
            {active.map((account) => (
                <Stat
                    key={account.id}
                    className="@container"
                    label={account.name}
                    value={<Figure room={room}>{money(account.balance_cents)}</Figure>}
                    hint={accountHint(account)}
                    tone={account.balance_cents.startsWith('-') ? 'danger' : 'neutral'}
                />
            ))}
        </section>
    );
}

/** Clients' money that the firm has held for too long. */
export function OverdueClientMoney({ count }: { count: number }) {
    if (count === 0) return null;
    return (
        <Notice
            tone="danger"
            role="status"
            title={
                count === 1
                    ? '1 recebimento de terceiros exige atenção'
                    : `${count} recebimentos de terceiros exigem atenção`
            }
            action={
                <Link
                    href={`${LEDGER_URL}/valores-de-terceiros`}
                    className="ax-focus-ring rounded-control font-semibold underline underline-offset-4"
                >
                    Ver valores de terceiros
                </Link>
            }
        >
            Confira o prazo de prestação de contas ao cliente.
        </Notice>
    );
}

type ActionsProps = {
    accounts: LedgerAccount[];
    canManage: boolean;
    isAdministrator: boolean;
    onTask: (task: LedgerTask) => void;
};

export function LedgerActions({ accounts, canManage, isAdministrator, onTask }: ActionsProps) {
    const task = (label: string, name: LedgerTask, more: Partial<MenuItem> = {}): MenuItem => ({
        label,
        onSelect: () => onTask(name),
        ...more,
    });
    const items = [
        canManage && task('Transferir entre contas', 'transfer', { disabled: activeAccounts(accounts).length < 2 }),
        canManage && task('Nova conta', 'account'),
        canManage && task('Nova categoria', 'category'),
        canManage && { label: impostosPtBR.configTitle, href: `${TAX_SETTINGS}#regime`, separated: true },
        isAdministrator && task(text.book, 'book', { separated: !canManage }),
    ];
    return (
        <>
            <Menu label="Mais ações" trigger={<Button variant="secondary">Mais</Button>} items={items} />
            {canManage && <Button onClick={() => onTask('entry')}>Novo lançamento</Button>}
        </>
    );
}
