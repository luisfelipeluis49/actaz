import { Head, usePage } from '@inertiajs/react';
import { NewTitleSection } from '../../../components/finance/part-b/NewTitleForm';
import { Notice } from '../../../components/finance/part-b/Notice';
import { TitlesFilterForm, TitlesHeader, TitlesTotals } from '../../../components/finance/part-b/TitlesPanels';
import { TitlesTable } from '../../../components/finance/part-b/TitlesTable';
import type {
    ChargeConfig,
    ChargePreview,
    FinanceTitle,
    Reminder,
    Settlement,
    TitleAccount,
    TitleCategory,
    TitleFilters,
    TitleKind,
    TitleTotals,
} from '../../../components/finance/part-b/titles-types';
import ErpLayout from '../../../layouts/ErpLayout';
import { financeTitleText as titlesText } from '../../../i18n/finance';
import { collectionText as collection } from '../../../i18n/finance-collection';

type Props = {
    firm: { name: string };
    kind: TitleKind;
    filters: TitleFilters;
    accounts: TitleAccount[];
    categories: TitleCategory[];
    titles: FinanceTitle[];
    settlements: Settlement[];
    charge_settings: ChargeConfig[];
    reminders: Reminder[];
    charge_previews: ChargePreview[];
    preview_date: string;
    collection_note: string;
    totals: TitleTotals;
};

function csvQuery(kind: TitleKind, filters: TitleFilters) {
    const query = new URLSearchParams({ kind });
    for (const [key, value] of Object.entries(filters)) if (value !== null) query.set(key, String(value));
    return query.toString();
}

export default function FinanceTitles(page: Props) {
    const { firm, kind, filters, accounts, categories, titles } = page;
    const { props } = usePage<{ auth?: { permissions?: string[] } }>();
    const canManage = props.auth?.permissions?.includes('finance.manage') ?? false;
    const visibleCategories = categories.filter(
        (category) => category.active && category.nature === (kind === 'receber' ? 'receita' : 'despesa'),
    );
    const title = kind === 'pagar' ? titlesText.payables : titlesText.receivables;
    const context = {
        accounts,
        settlements: page.settlements,
        chargeSettings: page.charge_settings,
        reminders: page.reminders,
        chargePreviews: page.charge_previews,
        previewDate: page.preview_date,
        canManage,
    };
    return (
        <ErpLayout firmName={firm.name} title={title} compact>
            <Head title={`${title} · ActaZ`} />
            <div className="mx-auto max-w-7xl space-y-6 p-2 sm:p-4">
                <TitlesHeader kind={kind} heading={title} csvQuery={csvQuery(kind, filters)} />
                {kind === 'receber' && <Notice tone="warning">{page.collection_note || collection.notice}</Notice>}
                <TitlesTotals totals={page.totals} />
                <TitlesFilterForm kind={kind} filters={filters} categories={visibleCategories} />
                {canManage && <NewTitleSection kind={kind} categories={visibleCategories} accounts={accounts} />}
                <TitlesTable titles={titles} context={context} />
            </div>
        </ErpLayout>
    );
}
