import { Head } from '@inertiajs/react';

import { shortDate } from '../../../components/finance/part-b/dates';
import { money } from '../../../components/finance/part-b/money';
import { Delinquency } from '../../../components/finance/part-b/overview/Delinquency';
import { Figures } from '../../../components/finance/part-b/overview/Figures';
import { Forecast } from '../../../components/finance/part-b/overview/Forecast';
import { Today } from '../../../components/finance/part-b/overview/Today';
import type { OverviewPage } from '../../../components/finance/part-b/overview/types';
import { financeOverviewText as text } from '../../../i18n/financeOverview';
import ErpLayout from '../../../layouts/ErpLayout';

export default function Finances(page: OverviewPage) {
    const { firm, cash } = page;
    const summary = text.summary(money(cash.today_cents), money(cash.forecast_cents), shortDate(cash.until));
    return (
        <ErpLayout firmName={firm.name} title={text.title} description={summary}>
            <Head title={`${text.title} · ActaZ`} />
            <div className="space-y-6">
                <Figures {...page} />
                <div className="grid gap-4 xl:grid-cols-[3fr_2fr]">
                    <Today {...page} />
                    <Delinquency aging={page.aging} />
                </div>
                <Forecast {...page} />
            </div>
        </ErpLayout>
    );
}
