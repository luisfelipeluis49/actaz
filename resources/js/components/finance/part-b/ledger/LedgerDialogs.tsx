import type { LedgerPage } from '../ledger-types';
import { BookDialog } from './BookDialog';
import { EditCategoryDialog, NewCategoryDialog } from './CategoryDialogs';
import { FiscalDialog } from './FiscalDialog';
import { NewAccountDialog } from './NewAccountDialog';
import { NewEntryDialog } from './NewEntryDialog';
import { ReceivingDialog } from './ReceivingDialog';
import { ReverseDialog } from './ReverseDialog';
import { TransferDialog } from './TransferDialog';

/** What the person asked to do: each one is a dialog. */
export type LedgerTask =
    | 'entry'
    | 'transfer'
    | 'account'
    | 'category'
    | 'fiscal'
    | 'book'
    | { edit: number }
    | { reverse: number }
    /** Where clients pay into an account. */
    | { receive: number };

/** The tab where the result of a dialog shows. */
export type LedgerTab = 'entries' | 'accounts' | 'categories';

type LedgerDialogsProps = {
    task: LedgerTask | null;
    page: LedgerPage;
    onClose: () => void;
    /** Something was added: its tab comes to the front, so the person sees it arrive. */
    onAdded: (tab: LedgerTab) => void;
};

export function LedgerDialogs({ task, page, onClose, onAdded }: LedgerDialogsProps) {
    if (task === null) return null;
    if (typeof task === 'object') return <RecordDialog task={task} page={page} onClose={onClose} />;
    const { accounts, fiscal } = page;
    const added = (tab: LedgerTab) => ({ onClose, onSaved: () => onAdded(tab) });
    switch (task) {
        case 'entry':
            return <NewEntryDialog page={page} {...added('entries')} />;
        case 'transfer':
            return <TransferDialog accounts={accounts} {...added('entries')} />;
        case 'account':
            return <NewAccountDialog {...added('accounts')} />;
        case 'category':
            return <NewCategoryDialog {...added('categories')} />;
        case 'fiscal':
            return <FiscalDialog fiscal={fiscal} onClose={onClose} />;
        case 'book':
            return <BookDialog onClose={onClose} />;
    }
}

type RecordTask = Extract<LedgerTask, object>;

/** Dialogs about one row of the page. */
function RecordDialog({ task, page, onClose }: { task: RecordTask; page: LedgerPage; onClose: () => void }) {
    if ('edit' in task) {
        const category = page.categories.find(({ id }) => id === task.edit);
        return category ? <EditCategoryDialog category={category} onClose={onClose} onSaved={onClose} /> : null;
    }
    if ('receive' in task) {
        const account = page.accounts.find(({ id }) => id === task.receive);
        const pixKey = page.pix_keys[task.receive];
        return account ? <ReceivingDialog account={account} pixKey={pixKey} onClose={onClose} /> : null;
    }
    const entry = page.entries.find(({ id }) => id === task.reverse);
    return entry ? <ReverseDialog entry={entry} onClose={onClose} /> : null;
}
