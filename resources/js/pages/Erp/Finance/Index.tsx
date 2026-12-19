import { Head, Link, usePage } from '@inertiajs/react';
import { AccountsSection } from '../../../components/finance/part-b/AccountsSection';
import { CategoriesSection } from '../../../components/finance/part-b/CategoriesSection';
import { EntriesTable } from '../../../components/finance/part-b/EntriesTable';
import { FiscalSettingsForm } from '../../../components/finance/part-b/FiscalSettingsForm';
import { BookSection, NewEntryForm, TransferSection } from '../../../components/finance/part-b/LedgerForms';
import type {
    FiscalSettings,
    LedgerAccount,
    LedgerCategory,
    LedgerEntry,
} from '../../../components/finance/part-b/ledger-types';
import { Badge, buttonClasses } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';
import { financeText as text } from '../../../i18n/finance';
import { collectionText } from '../../../i18n/finance-collection';

type Props = {
    firm: { name: string };
    accounts: LedgerAccount[];
    categories: LedgerCategory[];
    entries: LedgerEntry[];
    fiscal: FiscalSettings;
    personal_expense_warning: boolean;
    client_fund_overdue_count: number;
};

const navLink = buttonClasses('secondary');

function FinanceLinks({ overdueCount }: { overdueCount: number }) {
    return (
        <div className="flex flex-wrap gap-3">
            <Link className={navLink} href="/erp/financeiro/valores-de-terceiros">
                Valores de terceiros
                {overdueCount > 0 && (
                    <Badge tone="danger" aria-label={`${overdueCount} recebimentos exigem atenção`}>
                        {overdueCount}
                    </Badge>
                )}
            </Link>
            <Link className={navLink} href="/erp/financeiro/despesas">
                Despesas de processos
            </Link>
            <Link className={navLink} href="/erp/financeiro/titulos">
                Contas a pagar e a receber
            </Link>
            <Link className={navLink} href="/erp/financeiro/fluxo-de-caixa">
                {collectionText.cashFlow}
            </Link>
            <Link className={navLink} href="/erp/financeiro/inadimplencia">
                {collectionText.aging}
            </Link>
            <Link className={navLink} href="/erp/financeiro/indices">
                {collectionText.indices}
            </Link>
            <Link className={navLink} href="/erp/financeiro/conciliacao">
                {text.reconciliation}
            </Link>
        </div>
    );
}

function EntriesSection({ props, canManage }: { props: Props; canManage: boolean }) {
    return (
        <section aria-labelledby="entries-title" className="space-y-4">
            <h2 id="entries-title" className="font-serif text-xl text-foreground">
                {text.entries}
            </h2>
            <EntriesTable
                accounts={props.accounts}
                categories={props.categories}
                entries={props.entries}
                canManage={canManage}
            />
            {canManage && (
                <NewEntryForm
                    accounts={props.accounts}
                    categories={props.categories}
                    fiscal={props.fiscal}
                    personalExpenseWarning={props.personal_expense_warning}
                />
            )}
        </section>
    );
}

export default function FinanceIndex(props: Props) {
    const { firm, accounts, categories, fiscal, client_fund_overdue_count } = props;
    const page = usePage<{ auth?: { permissions?: string[]; is_administrator?: boolean } }>();
    const canManage = page.props.auth?.permissions?.includes('finance.manage') ?? false;
    const isAdministrator = page.props.auth?.is_administrator ?? false;
    return (
        <ErpLayout firmName={firm.name} title={text.title} compact>
            <Head title={`${text.title} · ActaZ`} />
            <div className="mx-auto max-w-7xl space-y-8">
                <FinanceLinks overdueCount={client_fund_overdue_count} />
                {canManage && <FiscalSettingsForm fiscal={fiscal} />}
                <AccountsSection accounts={accounts} canManage={canManage} isAdministrator={isAdministrator} />
                <CategoriesSection categories={categories} canManage={canManage} />
                <EntriesSection props={props} canManage={canManage} />
                {canManage && <TransferSection accounts={accounts} />}
                {isAdministrator && <BookSection />}
            </div>
        </ErpLayout>
    );
}
