import { Head } from '@inertiajs/react';
import { useMemo } from 'react';

import { type FlowPage, flowOf } from '../../../components/finance/part-b/cash-flow/flow';
import { FlowChart, Legend } from '../../../components/finance/part-b/cash-flow/FlowChart';
import {
    csvAddress,
    FlowFilterBar,
    flowSummary,
    LateTitles,
    LowBalance,
    StartsLater,
    useFlowFilters,
} from '../../../components/finance/part-b/cash-flow/FlowHead';
import { FlowTable } from '../../../components/finance/part-b/cash-flow/FlowTable';
import { today } from '../../../components/finance/part-b/dates';
import { LedgerIcon } from '../../../components/finance/part-b/icons';
import { Button, buttonClasses, EmptyState, type Filters, Section } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

function NoMovement({ filters }: { filters: Filters }) {
    const clear = (
        <Button variant="secondary" onClick={filters.clear}>
            Limpar filtros
        </Button>
    );
    return (
        <EmptyState
            icon={<LedgerIcon />}
            title={filters.active ? 'Nada entra nem sai com estes filtros' : 'Nenhum movimento neste período'}
            action={filters.active && clear}
        >
            {!filters.active && 'Os lançamentos e as contas a pagar e a receber aparecem aqui.'}
        </EmptyState>
    );
}

export default function CashFlow(page: FlowPage) {
    const { firm, rows, accounts, filters: shown, starting_balance_cents } = page;
    const now = today();
    const flow = useMemo(
        () => flowOf({ rows, filters: shown, starting_balance_cents }, now),
        [rows, shown, starting_balance_cents, now],
    );
    const choices = useFlowFilters(shown, now);
    const exportButton = (
        <a href={csvAddress(shown)} download className={buttonClasses('secondary')}>
            Exportar CSV
        </a>
    );
    return (
        <ErpLayout
            firmName={firm.name}
            title="Fluxo de caixa"
            description={flowSummary(flow, page, now)}
            actions={rows.length > 0 && exportButton}
        >
            <Head title="Fluxo de caixa · ActaZ" />
            <div className="space-y-6">
                <LowBalance flow={flow} grouping={shown.grouping} />
                <FlowFilterBar accounts={accounts} {...choices} />
                <StartsLater flow={flow} from={shown.from} />
                {rows.length === 0 || flow.startingBalance === null ? (
                    <NoMovement filters={choices.filters} />
                ) : (
                    <>
                        <Section title="Entradas, saídas e saldo" actions={<Legend />}>
                            <FlowChart flow={flow} grouping={shown.grouping} now={now} />
                            <LateTitles overdue={flow.overdue} />
                        </Section>
                        <FlowTable page={page} startingBalance={flow.startingBalance} now={now} />
                    </>
                )}
            </div>
        </ErpLayout>
    );
}
