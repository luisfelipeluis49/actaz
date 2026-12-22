import { type RefObject, useRef } from 'react';

import { Lively, type ThumbTrail } from '../../motion';
import { Button, type ButtonProps, cn } from '../../ui';
import { CrmIcon, type CrmIconName } from '../icons';
import { SplitRow, splitRow } from '../SplitView';
import { type Editor, useLeave } from './useEditor';

export type EditorEntry = { id: number; title: string; note: string };

type EditorListProps<T extends EditorEntry> = {
    label: string;
    icon: CrmIconName;
    editor: Editor<T>;
    /** Stands in the list for the one being written. */
    newLabel: string;
};

function Mark({ icon, current }: { icon: CrmIconName; current: boolean }) {
    return (
        <span
            className={cn(
                'grid size-9 place-items-center rounded-full transition-colors',
                current ? 'bg-highlight text-highlight-foreground' : 'bg-surface-subtle text-foreground-muted',
            )}
        >
            <CrmIcon name={icon} />
        </span>
    );
}

/** The entries of a settings list. The one being written is at the top, and goes to its place once saved. */
export function EditorList<T extends EditorEntry>({ label, icon, editor, newLabel }: EditorListProps<T>) {
    const trail: ThumbTrail = useRef(null);
    const leave = useLeave(editor.unsaved);
    const written = { key: editor.keyOf(), current: true, title: newLabel, note: '', open: () => undefined };
    const saved = editor.listed.map((entry) => ({
        key: editor.keyOf(entry),
        current: entry.id === editor.current?.id,
        title: entry.title,
        note: entry.note,
        open: () => editor.open(entry),
    }));
    return (
        <Lively aria-label={label} className="relative space-y-1">
            {[...(editor.isNew ? [written] : []), ...saved].map(({ key, open, ...row }) => (
                <li key={key} className="list-none">
                    <button
                        type="button"
                        aria-current={row.current || undefined}
                        onClick={() => !row.current && leave(open)}
                        className={splitRow}
                    >
                        <SplitRow {...row} trail={trail} lead={<Mark icon={icon} current={row.current} />} />
                    </button>
                </li>
            ))}
        </Lively>
    );
}

/** Starts a new entry, unless there is something to lose and the person thinks better of it. */
export function NewEntryButton({
    unsaved,
    onClick,
    ...rest
}: ButtonProps & { unsaved: RefObject<boolean>; onClick: () => void }) {
    const leave = useLeave(unsaved);
    return <Button {...rest} onClick={() => leave(onClick)} />;
}
