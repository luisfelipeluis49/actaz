import { useToast } from '../../../ui';
import { CancelExpenseDialog } from './CancelExpenseDialog';
import { ChargeClientDialog } from './ChargeClientDialog';
import { ExpenseDialog } from './ExpenseDialog';
import type { ExpenseTask } from './ExpensesTable';
import type { ExpensesPage } from './types';

/** The dialog that is open: a new expense, a charge of a client, or something to do with one of the list. */
export type OpenExpenseTask = { task: 'new' } | { task: 'charge' } | { task: ExpenseTask; id: number } | null;

type ExpenseDialogsProps = {
    open: OpenExpenseTask;
    page: ExpensesPage;
    caseId: number | null;
    onClose: () => void;
    /** Shows a list in which a new expense is sure to be. */
    showNew?: () => void;
};

/** One place for the dialogs of the page, so a row can leave the list while its dialog folds. */
export function ExpenseDialogs({ open, page, caseId, onClose, showNew }: ExpenseDialogsProps) {
    const { notify } = useToast();
    if (!open) return null;
    const { accounts, categories, expenses } = page;
    const expense = 'id' in open ? expenses.find(({ id }) => id === open.id) : undefined;
    const saved = (title: string) => () => {
        notify({ tone: 'success', title });
        onClose();
    };
    const shared = { accounts, categories, caseId, onClose };
    if (open.task === 'new')
        return <ExpenseDialog {...shared} onSaved={saved('Despesa registrada')} readAgain={showNew} />;
    if (open.task === 'charge')
        return (
            <ChargeClientDialog
                expenses={expenses}
                start={expense}
                onClose={onClose}
                onSaved={saved('Conta a receber criada')}
            />
        );
    if (!expense) return null;
    if (open.task === 'cancel')
        return <CancelExpenseDialog expense={expense} onClose={onClose} onSaved={saved('Despesa cancelada')} />;
    return <ExpenseDialog {...shared} expense={expense} onSaved={saved('Despesa atualizada')} />;
}
