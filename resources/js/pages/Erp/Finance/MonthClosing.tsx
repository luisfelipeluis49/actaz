import { Head } from '@inertiajs/react';

import { PageFlash } from '../../../components/adm/AdmUi';
import { History } from '../../../components/finance/part-b/closing/History';
import { MonthReview } from '../../../components/finance/part-b/closing/MonthReview';
import { Months } from '../../../components/finance/part-b/closing/Months';
import type { Closing, MonthRow, Review } from '../../../components/finance/part-b/closing/types';
import { closingText as text } from '../../../i18n/month-closing';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = {
    firm: { name: string };
    months: MonthRow[];
    review: Review;
    history: Closing[];
    can_view_taxes: boolean;
    can_close: boolean;
    can_reopen: boolean;
};

export default function MonthClosing(props: Props) {
    const { review } = props;
    return (
        <ErpLayout firmName={props.firm.name} title={text.title} description={text.intro}>
            <Head title={`${text.title} · ActaZ`} />
            <PageFlash />
            <div className="grid items-start gap-6 lg:grid-cols-[18rem_minmax(0,1fr)]">
                <Months months={props.months} month={review.month} />
                <div className="min-w-0 space-y-6">
                    <MonthReview review={review} canClose={props.can_close} canReopen={props.can_reopen} />
                    <History history={props.history} />
                </div>
            </div>
        </ErpLayout>
    );
}
