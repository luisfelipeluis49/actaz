import { Head } from '@inertiajs/react';

import { AgingTable } from '../../../components/finance/part-b/aging/AgingTable';
import { AgingTiles, owedCents } from '../../../components/finance/part-b/aging/AgingTiles';
import { type AgingPage, daysText } from '../../../components/finance/part-b/aging/clients';
import { shortDate } from '../../../components/finance/part-b/dates';
import { CheckIcon } from '../../../components/finance/part-b/icons';
import { money } from '../../../components/finance/part-b/money';
import { EmptyState } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

/** "R$ 10.680,00 em 3 títulos vencidos, o mais antigo há 22 dias". */
function agingSummary(page: AgingPage): string {
    const { length: count } = page.rows;
    if (count === 0) return 'Nenhum título vencido';
    const oldest = daysText(Math.max(...page.rows.map((row) => row.overdue_days)));
    const owed = money(owedCents(page));
    return count === 1
        ? `${owed} em 1 título, vencido há ${oldest}`
        : `${owed} em ${count} títulos vencidos, o mais antigo há ${oldest}`;
}

export default function Aging(page: AgingPage) {
    return (
        <ErpLayout firmName={page.firm.name} title="Inadimplência" description={agingSummary(page)}>
            <Head title="Inadimplência · ActaZ" />
            {page.rows.length === 0 ? (
                <EmptyState icon={<CheckIcon />} title="Nenhum cliente em atraso">
                    Tudo o que venceu até hoje foi recebido.
                </EmptyState>
            ) : (
                <div className="space-y-6">
                    <AgingTiles {...page} />
                    <AgingTable rows={page.rows} />
                    <p className="text-xs text-foreground-muted">
                        Valor principal, sem juros nem multa. Dias corridos até {shortDate(page.today)}.
                    </p>
                </div>
            )}
        </ErpLayout>
    );
}
