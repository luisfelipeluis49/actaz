import { Head, router } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { useState } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';

type Client = {
    contact_id: number;
    client_name: string;
    last_billing_or_payment_on: string | null;
    contract_mandate_ended_on: string | null;
    retention_ends_on: string | null;
};
type Props = {
    firm: { name: string };
    tax_proceeding: [boolean, string | null];
    clients: Client[];
    can_manage: boolean;
    purge_note: string;
};
const table = 'min-w-[700px] w-full text-left text-sm';

export default function FinanceRetention({ firm, tax_proceeding, clients, can_manage, purge_note }: Props) {
    const [open, setOpen] = useState(tax_proceeding[0]);
    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const data = new FormData(event.currentTarget);
        router.post('/erp/financeiro/retencao', {
            tax_proceeding_open: open,
            tax_proceeding_note: open ? data.get('tax_proceeding_note') : null,
        });
    }
    return (
        <ErpLayout firmName={firm.name} title="Retenção documental" compact>
            <Head title="Retenção documental · ActaZ" />
            <main className="mx-auto max-w-6xl space-y-6">
                <header className="space-y-2">
                    <h1 className="text-2xl font-semibold">Retenção documental e fiscal</h1>
                    <p className="text-sm text-slate-700">
                        Documentos financeiros e fiscais ficam retidos até 31/12 do quinto ano contado da regra
                        tributária aplicável. Um processo fiscal aberto suspende qualquer exclusão.
                    </p>
                </header>
                <form onSubmit={submit} className="space-y-4 rounded-xl border border-slate-200 bg-white p-5">
                    <label className="flex min-h-10 items-center gap-3 font-medium">
                        <input
                            type="checkbox"
                            checked={open}
                            disabled={!can_manage}
                            onChange={(event) => setOpen(event.target.checked)}
                        />
                        Processo fiscal em aberto
                    </label>
                    {open && (
                        <div className="grid gap-1">
                            <label htmlFor="retention-note" className="text-sm font-medium">
                                Nota sobre o processo fiscal
                            </label>
                            <textarea
                                id="retention-note"
                                name="tax_proceeding_note"
                                required
                                maxLength={240}
                                disabled={!can_manage}
                                defaultValue={tax_proceeding[1] ?? ''}
                                className="min-h-24 rounded border border-slate-300 p-3"
                            />
                        </div>
                    )}
                    {can_manage && (
                        <button className="min-h-10 rounded bg-slate-900 px-4 py-2 font-semibold text-white">
                            Salvar configuração
                        </button>
                    )}
                </form>
                <p className="rounded-lg border border-slate-200 bg-slate-50 p-4 text-sm">
                    {purge_note} O prazo exibido por cliente é informativo e considera o maior período entre a última
                    cobrança/pagamento e o fim do contrato ou mandato registrado.
                </p>
                <section aria-labelledby="retention-clients-heading" className="space-y-3">
                    <h2 id="retention-clients-heading" className="text-xl font-semibold">
                        Prazo informativo por cliente
                    </h2>
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Prazos de retenção por cliente"
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="p-3 text-left">
                                Nenhum dado é eliminado automaticamente. Os prazos são calculados pela última cobrança
                                ou pagamento e pelo encerramento registrado.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Cliente
                                    </th>
                                    <th scope="col" className="p-3">
                                        Última cobrança/pagamento
                                    </th>
                                    <th scope="col" className="p-3">
                                        Fim do contrato/mandato
                                    </th>
                                    <th scope="col" className="p-3">
                                        Retenção até
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {clients.map((client) => (
                                    <tr key={client.contact_id} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {client.client_name}
                                        </th>
                                        <td className="p-3">{client.last_billing_or_payment_on ?? '—'}</td>
                                        <td className="p-3">{client.contract_mandate_ended_on ?? '—'}</td>
                                        <td className="p-3">{client.retention_ends_on ?? 'Sem data-base'}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
            </main>
        </ErpLayout>
    );
}
