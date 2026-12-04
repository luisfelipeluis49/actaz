import { Head } from '@inertiajs/react';
import { formatIsoDateBR } from '../../../i18n/cases';
import { retentionText } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    records: {
        id: number;
        kind: 'ex_lead' | 'ex_cliente';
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
                <div className="overflow-x-auto rounded-lg border border-slate-200 bg-white">
                    <table className="w-full text-left text-sm">
                        <thead className="border-b border-slate-200 bg-slate-50">
                            <tr>
                                <th scope="col" className="px-4 py-3 font-semibold">
                                    {retentionText.kind}
                                </th>
                                <th scope="col" className="px-4 py-3 font-semibold">
                                    {retentionText.name}
                                </th>
                                <th scope="col" className="px-4 py-3 font-semibold">
                                    {retentionText.opponents}
                                </th>
                                <th scope="col" className="px-4 py-3 font-semibold">
                                    {retentionText.triagedOn}
                                </th>
                                <th scope="col" className="px-4 py-3 font-semibold">
                                    {retentionText.erasedOn}
                                </th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-slate-200">
                            {records.map((record) => (
                                <tr key={record.id}>
                                    <td className="px-4 py-3">
                                        {record.kind === 'ex_cliente'
                                            ? retentionText.formerClient
                                            : retentionText.formerLead}
                                    </td>
                                    <td className="px-4 py-3 font-medium [overflow-wrap:anywhere]">{record.name}</td>
                                    <td className="px-4 py-3 [overflow-wrap:anywhere]">
                                        {record.opponents.join(', ') || '—'}
                                    </td>
                                    <td className="px-4 py-3">{formatIsoDateBR(record.triage_date)}</td>
                                    <td className="px-4 py-3">{formatIsoDateBR(record.erased_on)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </ErpLayout>
    );
}
