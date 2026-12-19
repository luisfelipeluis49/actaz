import { formatFinanceCents } from '../../../../i18n/finance-money';
import { Button, buttonClasses, cn, FormField, Input, Select, TableBody } from '../../../ui';
import { FinanceTable, HeadRow, MutedText, SectionTitle } from '../shared';
import { ExpenseRow } from './ExpenseRow';
import { type Account, type Category, type Expense, funding, pageHref, statusLabel } from './types';

type ListProps = {
    expenses: Expense[];
    accounts: Account[];
    categories: Category[];
    currentPage: number;
    perPage: number;
    filteredTotal: number;
    totalCents: string;
    contactId: number | null;
    canManage: boolean;
    canLog: boolean;
    isCaseContext: boolean;
};

const toOptions = (labels: Record<string, string>) =>
    Object.entries(labels).map(([value, label]) => ({ value, label }));

function ExpenseFilters({ contactId }: { contactId: number | null }) {
    return (
        <search aria-label="Filtros de despesas">
            <form method="get" action="/erp/financeiro/despesas" className="flex flex-wrap items-end gap-2">
                <FormField label="Processo">
                    <Input className="min-w-32" name="case_id" inputMode="numeric" />
                </FormField>
                <FormField label="Cliente">
                    <Input className="min-w-32" name="contact_id" inputMode="numeric" defaultValue={contactId ?? ''} />
                </FormField>
                <FormField label="Situação">
                    <Select name="status" options={[{ value: '', label: 'Todas' }, ...toOptions(statusLabel)]} />
                </FormField>
                <FormField label="Custeio">
                    <Select name="funding_state" options={[{ value: '', label: 'Todos' }, ...toOptions(funding)]} />
                </FormField>
                <Button type="submit" variant="secondary">
                    Filtrar
                </Button>
            </form>
        </search>
    );
}

function ExpensePagination({
    currentPage,
    perPage,
    filteredTotal,
}: Pick<ListProps, 'currentPage' | 'perPage' | 'filteredTotal'>) {
    const atStart = currentPage <= 1;
    const atEnd = currentPage * perPage >= filteredTotal;
    const pageLink = (disabled: boolean) =>
        cn(buttonClasses('secondary'), disabled && 'pointer-events-none opacity-50');
    return (
        <nav className="flex items-center justify-between gap-3" aria-label="Paginação de despesas">
            <a className={pageLink(atStart)} aria-disabled={atStart} href={pageHref(currentPage - 1)}>
                Página anterior
            </a>
            <MutedText className="tabular-nums">
                {Math.min((currentPage - 1) * perPage + 1, filteredTotal)}–
                {Math.min(currentPage * perPage, filteredTotal)} de {filteredTotal}
            </MutedText>
            <a className={pageLink(atEnd)} aria-disabled={atEnd} href={pageHref(currentPage + 1)}>
                Próxima página
            </a>
        </nav>
    );
}

function ExpenseTable({ expenses, accounts, categories, canManage, canLog }: ListProps) {
    return (
        <FinanceTable
            label="Tabela de despesas; role horizontalmente para ver todas as colunas"
            caption="Despesas registradas por processo"
            minWidth="min-w-[1120px]"
        >
            <HeadRow labels={['Despesa', 'Data', 'Valor', 'Processo / cliente', 'Situação', 'Comprovantes', 'Ações']} />
            <TableBody>
                {expenses.map((expense) => (
                    <ExpenseRow
                        key={expense.id}
                        expense={expense}
                        accounts={accounts}
                        categories={categories}
                        canManage={canManage}
                        canLog={canLog}
                    />
                ))}
            </TableBody>
        </FinanceTable>
    );
}

/** "Despesas registradas": summary line, filters, the table and pagination. */
export function ExpenseList(props: ListProps) {
    const { expenses, currentPage, perPage, filteredTotal } = props;
    return (
        <section aria-labelledby="expense-list-title" className="grid gap-3">
            <div className="flex flex-wrap items-end justify-between gap-3">
                <div>
                    <SectionTitle id="expense-list-title" size="lg">
                        Despesas registradas
                    </SectionTitle>
                    <MutedText>
                        {filteredTotal} registros · total {formatFinanceCents(props.totalCents)} · página {currentPage}
                    </MutedText>
                </div>
                {!props.isCaseContext && <ExpenseFilters contactId={props.contactId} />}
            </div>
            <ExpenseTable {...props} />
            {expenses.length === 0 && (
                <p className="rounded-card border border-dashed border-border-strong p-6 text-center text-foreground-muted">
                    Nenhuma despesa encontrada.
                </p>
            )}
            {filteredTotal > perPage && (
                <ExpensePagination currentPage={currentPage} perPage={perPage} filteredTotal={filteredTotal} />
            )}
        </section>
    );
}
