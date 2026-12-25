import { Head, router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { BlockedWork } from '../../../components/finance/part-b/BlockedWork';
import { IssSettingsForm } from '../../../components/finance/part-b/InvoicingForms';
import { InvoiceListSection } from '../../../components/finance/part-b/InvoicingList';
import { type DraftCreateData, QueueSection, type Selection } from '../../../components/finance/part-b/InvoicingQueue';
import { NfseSettingsCard } from '../../../components/finance/part-b/NfseSettingsCard';
import type {
    BlockedItem,
    DraftItem,
    ExpenseQueueItem,
    FirmCertificateSummary,
    FirmNfseSettings,
    Invoice,
    InvoicePages,
    InvoicingCategory,
    InvoicingFilters,
    IssSettings,
    NfseDocumentSummary,
    ProviderRoute,
    QueueItem,
    RestrictedBlocked,
    RestrictedExpenseRow,
    RestrictedRow,
    WithholdingPreview,
} from '../../../components/finance/part-b/invoicing-types';
import ErpLayout from '../../../layouts/ErpLayout';
import { invoicingText as text } from '../../../i18n/invoicing';

type Props = {
    firm: { name: string };
    queue: QueueItem[];
    expense_queue: ExpenseQueueItem[];
    restricted: RestrictedRow[];
    restricted_expenses: RestrictedExpenseRow[];
    blocked: BlockedItem[];
    restricted_blocked: RestrictedBlocked | null;
    can_make_client: boolean;
    invoices: Invoice[];
    pages: InvoicePages;
    drafts: Record<number, DraftItem[]>;
    withholding_previews?: Record<number, WithholdingPreview>;
    categories: InvoicingCategory[];
    can_manage: boolean;
    can_add_manual: boolean;
    is_admin: boolean;
    month: string;
    today: string;
    legal_form: string;
    tax_regime: string;
    iss_settings: IssSettings;
    iss_rate_options: number[];
    filters: InvoicingFilters;
    nfse_settings: FirmNfseSettings;
    nfse_route: ProviderRoute;
    nfse_cert_custody_enabled: boolean;
    firm_certificates: FirmCertificateSummary[];
    nfse_documents: Record<number, NfseDocumentSummary>;
    nfse_test_documents?: Record<number, NfseDocumentSummary>;
    nfse_rules_start: string;
    nfse_production_notice: string | null;
};

const toggle = (id: number, checked: boolean) => (current: number[]) =>
    checked ? [...current, id] : current.filter((value) => value !== id);

function useDraftQueue(props: Props) {
    const [selected, setSelected] = useState<number[]>(props.queue.map((item) => item.time_entry_id));
    const [selectedExpenses, setSelectedExpenses] = useState<number[]>(
        props.expense_queue.map((item) => item.expense_id),
    );
    const [creating, setCreating] = useState(false);
    const create = useForm<DraftCreateData>({
        client_id: 0,
        time_entry_ids: [],
        expense_ids: [],
        competence_month: props.month,
        public_body_payer: false,
        client_is_company: null,
        client_is_simples_nacional: null,
        free_text: '',
    });
    const selection: Selection = {
        selected,
        selectedExpenses,
        toggleTime: (id, checked) => setSelected(toggle(id, checked)),
        toggleExpense: (id, checked) => setSelectedExpenses(toggle(id, checked)),
    };
    const submitDraft = (clientId: number, rows: QueueItem[], expenseRows: ExpenseQueueItem[]) => {
        const timeEntryIds = rows.filter((row) => selected.includes(row.time_entry_id)).map((row) => row.time_entry_id);
        const expenseIds = expenseRows
            .filter((row) => selectedExpenses.includes(row.expense_id))
            .map((row) => row.expense_id);
        router.post(
            '/erp/financeiro/faturamento',
            { ...create.data, client_id: clientId, time_entry_ids: timeEntryIds, expense_ids: expenseIds },
            {
                preserveScroll: true,
                preserveState: 'errors',
                onStart: () => setCreating(true),
                onFinish: () => setCreating(false),
            },
        );
    };
    return { create, selection, creating, submitDraft };
}

function InvoiceList({ props }: { props: Props }) {
    const defaultCategory = props.categories.find(
        (category) => category.code === 'honorarios_contratuais' && category.active,
    )?.id;
    return (
        <InvoiceListSection
            invoices={props.invoices}
            pages={props.pages}
            drafts={props.drafts}
            withholdingPreviews={props.withholding_previews}
            queue={props.queue}
            expenseQueue={props.expense_queue}
            categories={props.categories}
            defaultCategory={defaultCategory}
            canManage={props.can_manage}
            canAddManual={props.can_add_manual}
            legalForm={props.legal_form}
            today={props.today}
            filters={props.filters}
            nfseEnabled={props.nfse_settings.enabled}
            nfseEnvironment={props.nfse_settings.environment}
            nfseDocuments={props.nfse_documents}
            nfseTestDocuments={props.nfse_test_documents ?? {}}
            isAdmin={props.is_admin}
        />
    );
}

const NFSE_ERROR_KEYS = ['nfse', 'preview', 'certificate', 'cert_custody', 'reason_text', 'reason_code', 'reason'];

function PageErrorsBanner() {
    const errors = usePage().props.errors as Record<string, string | undefined> | undefined;
    const entries = NFSE_ERROR_KEYS.map((key) => errors?.[key]).filter(
        (msg): msg is string => typeof msg === 'string' && msg.length > 0,
    );
    if (entries.length === 0) {
        return null;
    }
    return (
        <div role="alert" className="grid gap-1 rounded-control border border-border bg-surface-subtle p-4 text-sm">
            <p className="font-semibold text-danger-emphasis">{text.nfse.errorBannerTitle}</p>
            <ul className="list-disc pl-5 text-danger-emphasis">
                {entries.map((msg) => (
                    <li key={msg}>{msg}</li>
                ))}
            </ul>
        </div>
    );
}

function TaxSettings(props: Props) {
    return (
        <>
            {props.can_manage && (
                <IssSettingsForm
                    settings={props.iss_settings}
                    rateOptions={props.iss_settings.iss_fixo ? [] : props.iss_rate_options}
                    isAdmin={props.is_admin}
                />
            )}
            {props.is_admin && (
                <NfseSettingsCard
                    settings={props.nfse_settings}
                    route={props.nfse_route}
                    certCustodyEnabled={props.nfse_cert_custody_enabled}
                    certificates={props.firm_certificates}
                    rulesStart={props.nfse_rules_start}
                    productionNotice={props.nfse_production_notice}
                />
            )}
        </>
    );
}

export default function InvoicingPage(props: Props) {
    const { create, selection, creating, submitDraft } = useDraftQueue(props);
    return (
        <ErpLayout firmName={props.firm.name} title={text.title} description={text.subtitle}>
            <Head title={text.title} />
            <div className="grid gap-6">
                <PageErrorsBanner />
                <TaxSettings {...props} />
                <BlockedWork
                    rows={props.blocked}
                    restricted={props.restricted_blocked}
                    canMakeClient={props.can_make_client}
                />
                {props.can_manage && (
                    <QueueSection
                        queue={props.queue}
                        expenseQueue={props.expense_queue}
                        restricted={props.restricted}
                        restrictedExpenses={props.restricted_expenses}
                        legalForm={props.legal_form}
                        taxRegime={props.tax_regime}
                        issFixo={props.iss_settings.iss_fixo}
                        canAddManual={props.can_add_manual}
                        create={create}
                        selection={selection}
                        creating={creating}
                        onCreate={submitDraft}
                    />
                )}
                <InvoiceList props={props} />
            </div>
        </ErpLayout>
    );
}
