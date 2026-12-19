import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import {
    FinanceNav,
    IndexEditor,
    type IndexFormData,
    type IndexRow,
    IndicesTable,
} from '../../../components/finance/part-b/IndicesParts';
import { Notice, PageTitle } from '../../../components/finance/part-b/Notice';
import ErpLayout from '../../../layouts/ErpLayout';
import { collectionText as text } from '../../../i18n/finance-collection';

type Props = { firm: { name: string }; indices: IndexRow[]; can_manage: boolean; bacen_notice: string };

export default function Indices({ firm, indices, can_manage, bacen_notice }: Props) {
    const form = useForm<IndexFormData>({ id: null, series: 'ipca', month: '', rate_ppm: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, month: `${data.month}-01` }));
        form.post('/erp/financeiro/indices');
    }
    return (
        <ErpLayout firmName={firm.name} title={text.indices} compact>
            <Head title={`${text.indices} · ActaZ`} />
            <main className="mx-auto max-w-6xl space-y-6 p-2 sm:p-4">
                <header className="flex flex-wrap items-end justify-between gap-3">
                    <div>
                        <p className="text-sm text-foreground-muted">{text.financeSection}</p>
                        <PageTitle>{text.indices}</PageTitle>
                    </div>
                    <FinanceNav />
                </header>
                <Notice tone="warning">{bacen_notice || text.bacenNotice}</Notice>
                {can_manage && <IndexEditor form={form} onSubmit={submit} />}
                <section aria-labelledby="indices-table-title" className="space-y-3">
                    <h2 id="indices-table-title" className="font-serif text-xl text-foreground">
                        {text.registeredValues}
                    </h2>
                    <IndicesTable indices={indices} form={form} canManage={can_manage} />
                    {indices.length === 0 && <p className="p-4 text-sm text-foreground-muted">{text.noRows}</p>}
                </section>
            </main>
        </ErpLayout>
    );
}
