import { Head, Link, usePage } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { paymentChargeText as t } from '../../../i18n/finance';
import { unreadableText } from '../../../i18n/unreadable';
import { Notice } from '../../../components/finance/part-a/shared';
import { BoletoGateSection } from '../../../components/finance/part-a/charges/BoletoGateSection';
import { ChargeCreateSection, PayerDocumentsSection } from '../../../components/finance/part-a/charges/ChargeForms';
import { ChargesListSection, InboxErrorsSection } from '../../../components/finance/part-a/charges/ChargesTables';
import { ConnectionSection } from '../../../components/finance/part-a/charges/ConnectionSection';
import type {
    Account,
    Charge,
    ChargeableTitle,
    Connection,
    InboxError,
} from '../../../components/finance/part-a/charges/types';

type Props = {
    firm: { name: string };
    administrator: boolean;
    connection: Connection | null;
    webhook_url: string | null;
    accounts: Account[];
    titles: ChargeableTitle[];
    selected_title_id: number | null;
    charges: Charge[];
    inbox_errors: InboxError[];
};

const backLink = 'ax-focus-ring rounded-control underline underline-offset-4';

function contactsOf(titles: ChargeableTitle[]) {
    const contactTitles = new Map<number, string>();
    for (const title of titles) {
        if (title.contact_id && title.contact_name) contactTitles.set(title.contact_id, title.contact_name);
    }
    return contactTitles;
}

function orderTitles(titles: ChargeableTitle[], selectedTitleId: number | null) {
    return selectedTitleId
        ? [...titles].sort((a, b) => Number(b.id === selectedTitleId) - Number(a.id === selectedTitleId))
        : titles;
}

function ChargesNotices({ flashToast, connection }: { flashToast: string | null; connection: Connection | null }) {
    return (
        <>
            {flashToast && (
                <Notice tone="success" role="status">
                    {flashToast}
                </Notice>
            )}
            {connection?.environment === 'sandbox' && (
                <Notice tone="warning" role="status" className="font-medium">
                    {t.testBanner}
                </Notice>
            )}
            {connection?.status === 'active' && connection.key_unreadable && (
                <Notice tone="warning" role="status">
                    {unreadableText.paymentKey}
                </Notice>
            )}
            {connection?.status === 'active' && connection.token_unreadable && (
                <Notice tone="warning" role="status">
                    {unreadableText.paymentToken}
                </Notice>
            )}
        </>
    );
}

/** Provider connection and boleto release (administrators only). */
function ProviderSections({ connection, webhook_url: webhookUrl, accounts }: Props) {
    const activeBankAccounts = accounts.filter((account) => account.active && account.kind === 'banco');
    return (
        <>
            <ConnectionSection
                connection={connection}
                webhookUrl={webhookUrl}
                activeBankAccounts={activeBankAccounts}
            />
            {connection?.status === 'active' && <BoletoGateSection connection={connection} />}
        </>
    );
}

export default function PaymentCharges(props: Props) {
    const { firm, administrator, connection, titles, charges } = props;
    const { props: page } = usePage<{ auth?: { permissions?: string[] }; flash?: Record<string, unknown> }>();
    const canManage = page.auth?.permissions?.includes('finance.manage') ?? false;
    const flashToast = typeof page.flash?.toast === 'string' ? page.flash.toast : null;
    const contactTitles = contactsOf(titles);
    const back = (
        <Link className={backLink} href="/erp/financeiro/titulos?kind=receber">
            ← {t.receivables}
        </Link>
    );
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle} lead={back}>
            <Head title={`${t.pageTitle} · ActaZ`} />
            <div className="space-y-6">
                <ChargesNotices flashToast={flashToast} connection={connection} />
                {administrator && <ProviderSections {...props} />}
                {canManage && (
                    <ChargeCreateSection
                        titles={titles}
                        orderedTitles={orderTitles(titles, props.selected_title_id)}
                        connection={connection}
                        charges={charges}
                    />
                )}
                {canManage && contactTitles.size > 0 && <PayerDocumentsSection contacts={contactTitles} />}
                <ChargesListSection charges={charges} canManage={canManage} />
                {administrator && <InboxErrorsSection items={props.inbox_errors} />}
            </div>
        </ErpLayout>
    );
}
