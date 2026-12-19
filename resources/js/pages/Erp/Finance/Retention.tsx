import { Head, router } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { useState } from 'react';
import { Notice, PageTitle } from '../../../components/finance/part-b/Notice';
import {
    type RetentionClient,
    RetentionSettings,
    RetentionTable,
} from '../../../components/finance/part-b/RetentionParts';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = {
    firm: { name: string };
    tax_proceeding: [boolean, string | null];
    clients: RetentionClient[];
    can_manage: boolean;
    purge_note: string;
};

function useRetentionActions(open: boolean) {
    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const data = new FormData(event.currentTarget);
        router.post('/erp/financeiro/retencao', {
            tax_proceeding_open: open,
            tax_proceeding_note: open ? data.get('tax_proceeding_note') : null,
        });
    }
    function updateClient(event: FormEvent<HTMLFormElement>, contactId: number) {
        event.preventDefault();
        const data = new FormData(event.currentTarget);
        router.post(`/erp/financeiro/retencao/clientes/${contactId}`, {
            contract_mandate_ended_on: data.get('contract_mandate_ended_on') || null,
            tax_document: data.get('tax_document') || null,
        });
    }
    return { submit, updateClient };
}

export default function FinanceRetention({ firm, tax_proceeding, clients, can_manage, purge_note }: Props) {
    const [open, setOpen] = useState(tax_proceeding[0]);
    const { submit, updateClient } = useRetentionActions(open);
    return (
        <ErpLayout firmName={firm.name} title="Retenção documental" compact>
            <Head title="Retenção documental · ActaZ" />
            <main className="mx-auto max-w-6xl space-y-6">
                <header className="space-y-2">
                    <PageTitle>Retenção documental e fiscal</PageTitle>
                    <p className="text-sm text-foreground-muted">
                        Documentos financeiros e fiscais ficam retidos até 31/12 do quinto ano contado da regra
                        tributária aplicável. Um processo fiscal aberto suspende qualquer exclusão.
                    </p>
                </header>
                <RetentionSettings
                    open={open}
                    setOpen={setOpen}
                    canManage={can_manage}
                    note={tax_proceeding[1]}
                    onSubmit={submit}
                />
                <Notice>
                    {purge_note} O prazo exibido por cliente é informativo e considera o maior período entre a última
                    cobrança/pagamento e o fim do contrato ou mandato registrado.
                </Notice>
                <section aria-labelledby="retention-clients-heading" className="space-y-3">
                    <h2 id="retention-clients-heading" className="font-serif text-2xl text-foreground">
                        Prazo informativo por cliente
                    </h2>
                    <RetentionTable clients={clients} canManage={can_manage} onSubmit={updateClient} />
                </section>
            </main>
        </ErpLayout>
    );
}
