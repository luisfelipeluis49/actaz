import { Head } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { clientFundsText as text } from '../../../i18n/client-funds';
import { buttonClasses } from '../../../components/ui';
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

/** The receipt form and the statement builder share one draft, inside the shell's confirm dialog. */
function ClientFundsWorkspace(props: ClientFundsProps) {
    const builder = useStatementBuilder(props);
    return (
        <div className="space-y-8">
            <BalancesSection balances={props.balances} />
            {props.can_manage && <ReceiptFormSection props={props} builder={builder} />}
            <ReceiptsSection receipts={props.receipts} />
            {props.can_manage && <AuthorizationSection props={props} />}
            {props.can_manage && <StatementBuilderSection props={props} builder={builder} />}
            <StatementsSection statements={props.statements} />
            {props.can_manage && <BankDetailsSection props={props} />}
        </div>
    );
}

export default function ClientFundsPage(props: ClientFundsProps) {
    const csv = (
        <a className={buttonClasses('secondary')} href={`${path}/prestacoes.csv`}>
            {text.downloadCsv}
        </a>
    );
    return (
        <ErpLayout firmName={props.firm.name} title={text.title} description={text.liabilityHint} actions={csv}>
            <Head title={`${text.title} · ${props.firm.name}`} />
            <ClientFundsWorkspace {...props} />
        </ErpLayout>
    );
}
