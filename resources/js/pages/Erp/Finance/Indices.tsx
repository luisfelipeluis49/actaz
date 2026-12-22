import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import {
    IndexEditor,
    type IndexFormData,
    type IndexRow,
    IndicesTable,
} from '../../../components/finance/part-b/IndicesParts';
import { Notice } from '../../../components/finance/part-b/Notice';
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
        <ErpLayout firmName={firm.name} title={text.indices} description={text.financeSection}>
            <Head title={`${text.indices} · ActaZ`} />
            <div className="space-y-6">
                <Notice tone="warning">{bacen_notice || text.bacenNotice}</Notice>
                {can_manage && <IndexEditor form={form} onSubmit={submit} />}
                <section aria-labelledby="indices-table-title" className="space-y-3">
                    <h2 id="indices-table-title" className="font-serif text-xl text-foreground">
                        {text.registeredValues}
                    </h2>
                    <IndicesTable indices={indices} form={form} canManage={can_manage} />
                    {indices.length === 0 && <p className="p-4 text-sm text-foreground-muted">{text.noRows}</p>}
                </section>
            </div>
        </ErpLayout>
    );
}
