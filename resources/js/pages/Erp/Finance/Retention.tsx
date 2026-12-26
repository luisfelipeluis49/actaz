import { Head, router } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { useState } from 'react';
import { Notice } from '../../../components/finance/part-b/Notice';
import {
    type RetentionClient,
    RetentionSettings,
    RetentionTable,
} from '../../../components/finance/part-b/RetentionParts';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = {
    firm: { name: string };
    tax_proceeding: { open: boolean; note: string | null; note_unreadable: boolean };
    clients: RetentionClient[];
    can_manage: boolean;
    purge_note: string;
};

function useSettingsForm(open: boolean) {
    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const data = new FormData(event.currentTarget);
        router.post('/erp/financeiro/retencao', {
            tax_proceeding_open: open,
            tax_proceeding_note: open ? data.get('tax_proceeding_note') : null,
        });
    }
    return submit;
}

export default function FinanceRetention({ firm, tax_proceeding, clients, can_manage, purge_note }: Props) {
    const [open, setOpen] = useState(tax_proceeding.open);
    const submit = useSettingsForm(open);
    return (
        <ErpLayout
            firmName={firm.name}
            title="Retenção documental e fiscal"
            description="Documentos financeiros e fiscais ficam retidos até 31/12 do quinto ano contado da regra tributária aplicável. Um processo fiscal aberto suspende qualquer exclusão."
        >
            <Head title="Retenção documental · ActaZ" />
            <div className="space-y-6">
                <RetentionSettings
                    open={open}
                    setOpen={setOpen}
                    canManage={can_manage}
                    note={tax_proceeding.note}
                    noteUnreadable={tax_proceeding.note_unreadable}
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
                    <RetentionTable clients={clients} canManage={can_manage} />
                </section>
            </div>
        </ErpLayout>
    );
}
