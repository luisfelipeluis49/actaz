import { Head } from '@inertiajs/react';
import { useState } from 'react';

import { ReceiptIcon } from '../../../components/finance/part-b/icons';
import { useFinanceAccess } from '../../../components/finance/part-b/permissions';
import type { TitleFilters, TitleKind, TitlesPage } from '../../../components/finance/part-b/titles-types';
import { AutoSendBanner } from '../../../components/finance/part-b/titles/AutoSendBanner';
import { type OpenTask, TitleDialogs } from '../../../components/finance/part-b/titles/TitleDialogs';
import {
    KindSwitch,
    TITLES_URL,
    TitlesFilterBar,
    titlesSummary,
    TitlesTiles,
    useTitleFilters,
} from '../../../components/finance/part-b/titles/TitlesHead';
import { TitlesTable, type TitleTask } from '../../../components/finance/part-b/titles/TitlesTable';
import { Button, EmptyState, type Filters, Menu } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

const WORDS = {
    receber: { title: 'Contas a receber', create: 'Nova conta a receber', nature: 'receita' },
    pagar: { title: 'Contas a pagar', create: 'Nova conta a pagar', nature: 'despesa' },
};

function csvAddress(kind: TitleKind, filters: TitleFilters) {
    const query = new URLSearchParams({ kind });
    for (const [key, value] of Object.entries(filters)) if (value !== null) query.set(key, String(value));
    return `${TITLES_URL}.csv?${query}`;
}

function NoTitles({ kind, filters, onCreate }: { kind: TitleKind; filters: Filters; onCreate?: () => void }) {
    if (filters.active) {
        return (
            <EmptyState
                icon={<ReceiptIcon />}
                title="Nenhum título com estes filtros"
                action={
                    <Button variant="secondary" onClick={filters.clear}>
                        Limpar filtros
                    </Button>
                }
            />
        );
    }
    return (
        <EmptyState
            icon={<ReceiptIcon />}
            title={kind === 'receber' ? 'Nenhuma conta a receber' : 'Nenhuma conta a pagar'}
            action={onCreate && <Button onClick={onCreate}>{WORDS[kind].create}</Button>}
        >
            {kind === 'receber'
                ? 'Cadastre honorários e reembolsos para acompanhar os vencimentos.'
                : 'Cadastre as despesas do escritório para acompanhar os vencimentos.'}
        </EmptyState>
    );
}

/** What the law and the Bar's code forbid when collecting fees. It is the server's text, unchanged. */
function CollectionNote({ children }: { children: string }) {
    return <p className="max-w-3xl text-xs leading-relaxed text-foreground-muted">{children}</p>;
}

function Actions({ kind, filters, onCreate }: { kind: TitleKind; filters: TitleFilters; onCreate?: () => void }) {
    const csv = { label: 'Exportar CSV', href: csvAddress(kind, filters), download: true };
    return (
        <>
            <Menu label="Mais ações" trigger={<Button variant="secondary">Mais</Button>} items={[csv]} />
            {onCreate && <Button onClick={onCreate}>{WORDS[kind].create}</Button>}
        </>
    );
}

/** The dialog that is open, and what happens once it has saved a new title. */
function useTasks(filters: Filters) {
    const [open, setOpen] = useState<OpenTask>(null);
    const close = () => setOpen(null);
    /* The answer to a new title is the whole list, so the filters let go and the new row is in sight. */
    const onCreated = () => {
        close();
        if (filters.active) filters.clear();
    };
    return { open, setOpen, close, onCreated };
}

type TitlesBodyProps = {
    page: TitlesPage;
    filters: Filters;
    categories: TitlesPage['categories'];
    canManage: boolean;
    onCreate?: () => void;
    onTask: (task: TitleTask, id: number) => void;
};

function TitlesBody({ page, filters, categories, canManage, onCreate, onTask }: TitlesBodyProps) {
    const { kind, titles, preview_date: today } = page;
    return (
        <div className="space-y-6">
            <KindSwitch kind={kind} />
            {kind === 'receber' && (
                <AutoSendBanner enabled={page.collection_reminders_auto_send} canManage={canManage} />
            )}
            <TitlesTiles kind={kind} totals={page.totals} titles={titles} today={today} />
            <TitlesFilterBar filters={filters} categories={categories} titles={titles} caseLabel={page.case_label} />
            {titles.length === 0 ? (
                <NoTitles kind={kind} filters={filters} onCreate={onCreate} />
            ) : (
                <TitlesTable
                    titles={titles}
                    settlements={page.settlements}
                    reminders={page.reminders}
                    today={today}
                    canManage={canManage}
                    onTask={(asked, { id }) => onTask(asked, id)}
                />
            )}
            {kind === 'receber' && <CollectionNote>{page.collection_note}</CollectionNote>}
        </div>
    );
}

export default function FinanceTitles(page: TitlesPage) {
    const { firm, kind } = page;
    const { canManage } = useFinanceAccess();
    const filters = useTitleFilters(kind, page.filters);
    const { open, setOpen, close, onCreated } = useTasks(filters);
    const { title: name, nature } = WORDS[kind];
    const categories = page.categories.filter((category) => category.active && category.nature === nature);
    const create = canManage ? () => setOpen({ task: 'new' }) : undefined;
    return (
        <ErpLayout
            firmName={firm.name}
            title={name}
            description={titlesSummary(page.totals)}
            actions={<Actions kind={kind} filters={page.filters} onCreate={create} />}
        >
            <Head title={`${name} · ActaZ`} />
            <TitlesBody
                page={page}
                filters={filters}
                categories={categories}
                canManage={canManage}
                onCreate={create}
                onTask={(task, id) => setOpen({ task, id })}
            />
            <TitleDialogs open={open} page={page} categories={categories} onClose={close} onCreated={onCreated} />
        </ErpLayout>
    );
}
