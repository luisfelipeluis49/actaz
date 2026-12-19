import { Head } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { Button, Card } from '../../../components/ui';
import { MonthRangeFields } from '../../../components/finance/part-a/MonthRangeFields';
import { Notice, PageHeader } from '../../../components/finance/part-a/shared';

type Props = {
    firm: { name: string };
    from: string;
    until: string;
    zip_available: boolean;
    recognition: string;
    formats: string[];
};
const labels: Record<string, string> = {
    ledger: 'Lançamentos do livro',
    accounts: 'Contas',
    categories: 'Categorias',
    titles: 'Títulos',
    settlements: 'Baixas e liquidações',
    invoices: 'Notas fiscais',
    withholding: 'Retenções de notas',
    expenses: 'Despesas (referências de comprovantes)',
    budget_actual: 'Orçado e realizado',
    third_party_subledger: 'Subledger de valores de terceiros',
    readme: 'README de colunas',
};

function validate(event: FormEvent<HTMLFormElement>) {
    const form = event.currentTarget;
    const start = form.elements.namedItem('from') as HTMLInputElement;
    const end = form.elements.namedItem('until') as HTMLInputElement;
    if (start.value > end.value) {
        event.preventDefault();
        end.setCustomValidity('O mês final deve ser igual ou posterior ao inicial.');
        end.reportValidity();
    } else {
        end.setCustomValidity('');
    }
}

function ExportFiles({ formats, query }: { formats: string[]; query: string }) {
    return (
        <ul className="grid gap-3 sm:grid-cols-2">
            {formats.map((kind) => (
                <li key={kind}>
                    <a
                        className="ax-focus-ring flex min-h-12 items-center justify-between rounded-card border border-border bg-surface px-4 font-medium text-foreground shadow-elev-1 hover:bg-surface-subtle"
                        href={`/erp/financeiro/exportacao/arquivos/${kind}?${query}`}
                    >
                        <span>{labels[kind] ?? kind}</span>
                        <span aria-hidden="true">↓</span>
                    </a>
                </li>
            ))}
        </ul>
    );
}

function ExportPeriodForm({ from, until }: { from: string; until: string }) {
    return (
        <Card className="p-4">
            <form
                action="/erp/financeiro/exportacao"
                method="get"
                onSubmit={validate}
                className="flex flex-wrap items-end gap-4"
            >
                <MonthRangeFields prefix="export" from={from} until={until} fromLabel="De" untilLabel="Até" />
                <Button type="submit">Atualizar período</Button>
            </form>
        </Card>
    );
}

export default function FinanceExport({ firm, from, until, zip_available, recognition, formats }: Props) {
    const query = `from=${encodeURIComponent(from)}&until=${encodeURIComponent(until)}`;
    return (
        <ErpLayout firmName={firm.name} title="Exportação contábil" compact>
            <Head title="Exportação contábil · ActaZ" />
            <main className="mx-auto max-w-4xl space-y-6">
                <PageHeader title="Exportação para o contador">
                    <p className="text-sm text-foreground-muted">
                        Selecione o período e baixe cada CSV. Todos os valores são inteiros em centavos de BRL; o README
                        descreve as colunas. Campos textuais têm escape de fórmulas.
                    </p>
                    <p className="text-sm text-foreground-muted">
                        Base fiscal ativa para orçado e realizado:{' '}
                        <strong className="text-foreground">
                            {recognition === 'caixa' ? 'caixa' : 'competência'}.
                        </strong>
                    </p>
                </PageHeader>
                <ExportPeriodForm from={from} until={until} />
                {!zip_available && (
                    <Notice tone="warning">
                        O repositório não inclui biblioteca ZIP; os arquivos são baixados individualmente. O subledger
                        apresenta os saldos atuais da obrigação de valores de terceiros, fora das receitas e do
                        Carnê-Leão.
                    </Notice>
                )}
                <ExportFiles formats={formats} query={query} />
            </main>
        </ErpLayout>
    );
}
