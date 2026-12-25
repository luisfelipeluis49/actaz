import type { TitleCategory, TitlesPage } from '../titles-types';
import { CancelTitleDialog } from './CancelTitleDialog';
import { ChargesDialog } from './ChargesDialog';
import { LinkedTitleDialog } from './LinkedTitleDialog';
import { NewTitleDialog } from './NewTitleDialog';
import { OwnTitleDialog } from './OwnTitleDialog';
import { RemindersDialog } from './RemindersDialog';
import { SettleDialog } from './SettleDialog';
import type { TitleTask } from './TitlesTable';

/** The dialog that is open: a new title, or something to do with one of the list. */
export type OpenTask = { task: 'new' } | { task: TitleTask; id: number } | null;

type TitleDialogsProps = {
    open: OpenTask;
    page: TitlesPage;
    /** Those a title of this kind can have. */
    categories: TitleCategory[];
    onClose: () => void;
    onCreated: () => void;
};

/** One place for the dialogs of the page, so a row can leave the list while its dialog folds. */
export function TitleDialogs({ open, page, categories, onClose, onCreated }: TitleDialogsProps) {
    if (!open) return null;
    const { kind, accounts } = page;
    if (open.task === 'new') return <NewTitleDialog {...{ kind, categories, accounts, onClose }} onSaved={onCreated} />;
    const title = page.titles.find(({ id }) => id === open.id);
    if (!title) return null;
    const mine = (item: { title_id: number }) => item.title_id === title.id;
    const shared = { title, onClose };
    if (open.task === 'charges') return <ChargesDialog {...shared} config={page.charge_settings.find(mine)} />;
    if (open.task === 'reminders')
        return (
            <RemindersDialog
                {...shared}
                reminders={page.reminders}
                autoSendEnabled={page.collection_reminders_auto_send}
            />
        );
    const origin = page.linked_titles.find(mine);
    if (open.task === 'cancel' && origin) return <LinkedTitleDialog {...shared} origin={origin} />;
    if (page.own_titles.title_ids.includes(title.id)) {
        return <OwnTitleDialog {...shared} task={open.task} own={page.own_titles} />;
    }
    if (open.task === 'cancel') return <CancelTitleDialog {...shared} />;
    const preview = page.charge_previews.find(mine);
    return <SettleDialog {...shared} accounts={accounts} chargePreview={preview} previewDate={page.preview_date} />;
}
