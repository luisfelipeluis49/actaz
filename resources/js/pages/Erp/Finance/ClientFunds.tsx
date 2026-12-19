import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { clientFundsText as text } from '../../../i18n/client-funds';
import { linkButton, PageHeader } from '../../../components/finance/part-a/shared';
import { AuthorizationSection } from '../../../components/finance/part-a/client-funds/AuthorizationSection';
import { BankDetailsSection } from '../../../components/finance/part-a/client-funds/BankDetailsSection';
import {
    BalancesSection,
    ReceiptsSection,
    StatementsSection,
} from '../../../components/finance/part-a/client-funds/FundsTables';
import { type ClientFundsProps, path } from '../../../components/finance/part-a/client-funds/funds-types';
import { ReceiptFormSection } from '../../../components/finance/part-a/client-funds/ReceiptForm';
import { StatementBuilderSection } from '../../../components/finance/part-a/client-funds/StatementBuilderSection';
import { useStatementBuilder } from '../../../components/finance/part-a/client-funds/useStatementBuilder';

function ClientFundsHeader() {
    return (
        <PageHeader
            eyebrow={text.finance}
            title={text.title}
            navLabel={text.financeNavigation}
            nav={
                <>
                    <Link className={linkButton} href="/erp/financeiro">
                        {text.finance}
                    </Link>
                    <Link className={linkButton} href="/erp/financeiro/despesas">
                        {text.expensesNavigation}
                    </Link>
                    <a className={linkButton} href={`${path}/prestacoes.csv`}>
                        {text.downloadCsv}
                    </a>
                </>
            }
        >
            <p className="max-w-3xl text-sm text-foreground-muted">{text.liabilityHint}</p>
        </PageHeader>
    );
}

export default function ClientFundsPage(props: ClientFundsProps) {
    const builder = useStatementBuilder(props);
    return (
        <ErpLayout firmName={props.firm.name} title={text.title} compact>
            <Head title={`${text.title} · ${props.firm.name}`} />
            <main className="mx-auto max-w-7xl space-y-8">
                <ClientFundsHeader />
                <BalancesSection balances={props.balances} />
                {props.can_manage && <ReceiptFormSection props={props} builder={builder} />}
                <ReceiptsSection receipts={props.receipts} />
                {props.can_manage && <AuthorizationSection props={props} />}
                {props.can_manage && <StatementBuilderSection props={props} builder={builder} />}
                <StatementsSection statements={props.statements} />
                {props.can_manage && <BankDetailsSection props={props} />}
            </main>
        </ErpLayout>
    );
}
