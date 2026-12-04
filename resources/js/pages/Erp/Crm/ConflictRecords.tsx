import { Head } from '@inertiajs/react';
import { formatIsoDateBR } from '../../../i18n/cases';
import { retentionText } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    records: {
        id: number;
        name: string;
        opponents: string[];
        triage_date: string;
        erased_on: string;
    }[];
}

export default function ConflictRecords({ firm, records }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={retentionText.records} compact>
            <Head title={retentionText.records} />
            {records.length === 0 ? (
                <p>{retentionText.empty}</p>
            ) : (
                <ul className="grid gap-4 lg:grid-cols-2">
                    {records.map((record) => (
                        <li key={record.id} className="rounded-lg border border-slate-200 bg-white p-4">
                            <h2 className="font-semibold [overflow-wrap:anywhere]">{record.name}</h2>
                            <dl className="mt-3 grid gap-2 text-sm">
                                {record.opponents.length > 0 && (
                                    <div>
                                        <dt className="font-medium">{retentionText.opponents}</dt>
                                        <dd className="[overflow-wrap:anywhere]">{record.opponents.join(', ')}</dd>
                                    </div>
                                )}
                                <div>
                                    <dt className="font-medium">{retentionText.triagedOn}</dt>
                                    <dd>{formatIsoDateBR(record.triage_date)}</dd>
                                </div>
                                <div>
                                    <dt className="font-medium">{retentionText.erasedOn}</dt>
                                    <dd>{formatIsoDateBR(record.erased_on)}</dd>
                                </div>
                            </dl>
                        </li>
                    ))}
                </ul>
            )}
        </ErpLayout>
    );
}
