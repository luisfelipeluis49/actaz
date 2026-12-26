import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { invoiceDocumentText as text } from '../../../i18n/invoice-document';
import { unreadableText } from '../../../i18n/unreadable';
import { Button, FormField, Textarea } from '../../ui';
import { brDate, type DraftItem } from './invoicing-types';

const LONGEST = 300;

/** The member's own words, for the person who writes the client's text. */
function WorkNote({ note, onUse }: { note: string; onUse: () => void }) {
    return (
        <div className="rounded-control bg-surface-subtle p-3 text-sm">
            <p className="font-medium">{text.workNote}</p>
            <p className="break-words whitespace-pre-line text-foreground-muted">{note}</p>
            <Button variant="ghost" size="sm" className="mt-1" onClick={onUse}>
                {text.useNote}
            </Button>
        </div>
    );
}

function TextForm({ item, url, close }: { item: DraftItem; url: string; close: () => void }) {
    const form = useForm({ text: item.has_own_text ? item.description : '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.patch(url, { preserveScroll: true, preserveState: true, onSuccess: close });
    };
    const note = item.work_note;
    return (
        <form className="grid w-full gap-3" onSubmit={submit}>
            {note && note !== unreadableText.placeholder && (
                <WorkNote note={note} onUse={() => form.setData('text', note.slice(0, LONGEST))} />
            )}
            <FormField label={text.itemText} hint={text.itemTextHint} error={form.errors.text}>
                <Textarea
                    rows={2}
                    maxLength={LONGEST}
                    value={form.data.text}
                    onChange={(event) => form.setData('text', event.target.value)}
                />
            </FormField>
            <div className="flex flex-wrap justify-end gap-2">
                <Button variant="ghost" size="sm" onClick={close}>
                    {text.cancel}
                </Button>
                <Button type="submit" size="sm" disabled={form.processing}>
                    {text.saveText}
                </Button>
            </div>
        </form>
    );
}

/** What the client reads of one activity, and the way to change it before the invoice is issued. */
export function DraftItemText({ item, invoiceId }: { item: DraftItem; invoiceId: number }) {
    const [open, setOpen] = useState(false);
    // Without a day, the activity is in a case that this person may not see.
    if (item.kind !== 'tempo' || !item.worked_on) return null;
    const url = `/erp/financeiro/faturamento/${invoiceId}/itens/${item.id}/texto`;
    if (open) return <TextForm item={item} url={url} close={() => setOpen(false)} />;
    return (
        <Button
            variant="ghost"
            size="sm"
            aria-label={text.itemTextOf(brDate(item.worked_on))}
            onClick={() => setOpen(true)}
        >
            {text.changeText}
        </Button>
    );
}
