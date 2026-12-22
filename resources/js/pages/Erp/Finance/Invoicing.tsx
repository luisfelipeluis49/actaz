import { Head, router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import { IssSettingsForm } from '../../../components/finance/part-b/InvoicingForms';
import { InvoiceListSection } from '../../../components/finance/part-b/InvoicingList';
import { type DraftCreateData, QueueSection, type Selection } from '../../../components/finance/part-b/InvoicingQueue';
import { NfseSettingsCard } from '../../../components/finance/part-b/NfseSettingsCard';
import type {
    DraftItem,
    ExpenseQueueItem,
    FirmCertificateSummary,
    FirmNfseSettings,
    Invoice,
    InvoicingCategory,
    InvoicingFilters,
    NfseDocumentSummary,
    ProviderRoute,
    QueueItem,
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
    invoices: Invoice[];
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
    iss_retention_bps: number;
    iss_fixo: boolean;
    filters: InvoicingFilters;
    nfse_settings: FirmNfseSettings;
    nfse_route: ProviderRoute;
    nfse_cert_custody_enabled: boolean;
    firm_certificates: FirmCertificateSummary[];
    nfse_documents: Record<number, NfseDocumentSummary>;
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
            nfseDocuments={props.nfse_documents}
        />
    );
}

export default function InvoicingPage(props: Props) {
    const { create, selection, creating, submitDraft } = useDraftQueue(props);
    return (
        <ErpLayout firmName={props.firm.name} title={text.title} description={text.subtitle}>
            <Head title={text.title} />
            <div className="grid gap-6">
                {props.can_manage && (
                    <IssSettingsForm retentionBps={props.iss_retention_bps} issFixo={props.iss_fixo} />
                )}
                {props.is_admin && (
                    <NfseSettingsCard
                        settings={props.nfse_settings}
                        route={props.nfse_route}
                        certCustodyEnabled={props.nfse_cert_custody_enabled}
                        certificates={props.firm_certificates}
                    />
                )}
                {props.can_manage && (
                    <QueueSection
                        queue={props.queue}
                        expenseQueue={props.expense_queue}
                        restricted={props.restricted}
                        restrictedExpenses={props.restricted_expenses}
                        legalForm={props.legal_form}
                        taxRegime={props.tax_regime}
                        issFixo={props.iss_fixo}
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
