import { useForm } from '@inertiajs/react';
import { type FormEvent, useId, useRef, useState } from 'react';
import { contactMergeText as text } from '../../i18n/crm';
import { crmButton } from './Fields';

interface Target {
    id: number;
    name: string;
    email: string | null;
    phone: string | null;
}

export default function ContactMergeDialog({ contactId }: { contactId: number }) {
    const dialog = useRef<HTMLDialogElement>(null);
    const titleId = useId();
    const searchId = useId();
    const targetId = useId();
    const [query, setQuery] = useState('');
    const [targets, setTargets] = useState<Target[]>([]);
    const [status, setStatus] = useState('');
    const [searching, setSearching] = useState(false);
    const form = useForm({ target_contact_id: '' });
    const selected = targets.find((target) => String(target.id) === form.data.target_contact_id);

    async function search(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.reset();
        form.clearErrors();
        setTargets([]);
        setSearching(true);
        setStatus(text.searching);
        try {
            const params = new URLSearchParams({ q: query.trim() });
            const response = await fetch(`/erp/crm/contatos/${contactId}/destinos?${params}`, {
                headers: { Accept: 'application/json' },
            });
            if (!response.ok) throw new Error();
            const results: Target[] = await response.json();
            setTargets(results);
            setStatus(results.length ? '' : text.empty);
        } catch {
            setStatus(text.failed);
        } finally {
            setSearching(false);
        }
    }

    function merge(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        if (selected) {
            form.transform(() => ({ target_contact_id: selected.id }));
            form.post(`/erp/crm/contatos/${contactId}/mesclar`);
        }
    }

    return (
        <>
            <button type="button" className={crmButton} onClick={() => dialog.current?.showModal()}>
                {text.open}
            </button>
            <dialog
                ref={dialog}
                aria-labelledby={titleId}
                className="m-auto max-h-[calc(100%-2rem)] w-[calc(100%-2rem)] max-w-lg overscroll-contain rounded-xl bg-white p-5 text-slate-900 shadow-xl backdrop:bg-slate-950/60"
            >
                <h2 id={titleId} className="text-lg font-semibold">
                    {text.open}
                </h2>
                <p className="mt-3 text-sm">{text.notice}</p>
                <form onSubmit={search} className="mt-4 space-y-2">
                    <label htmlFor={searchId} className="block text-sm font-medium">
                        {text.searchLabel}
                    </label>
                    <div className="flex gap-2">
                        <input
                            autoFocus
                            id={searchId}
                            type="search"
                            required
                            maxLength={120}
                            value={query}
                            onChange={(event) => setQuery(event.target.value)}
                            className="min-w-0 flex-1 rounded border border-slate-500 px-2 py-1"
                        />
                        <button type="submit" className={crmButton} disabled={searching || form.processing}>
                            {text.search}
                        </button>
                    </div>
                    <p role="status" className="text-sm">
                        {status}
                    </p>
                </form>
                <form onSubmit={merge} className="mt-3 space-y-3">
                    {targets.length > 0 && (
                        <>
                            <label htmlFor={targetId} className="block text-sm font-medium">
                                {text.choose}
                            </label>
                            <select
                                id={targetId}
                                required
                                value={form.data.target_contact_id}
                                onChange={(event) => form.setData('target_contact_id', event.target.value)}
                                className="w-full rounded border border-slate-500 px-2 py-1"
                            >
                                <option value="">{text.choose}</option>
                                {targets.map((target) => (
                                    <option key={target.id} value={target.id}>
                                        {target.name} (#{target.id})
                                    </option>
                                ))}
                            </select>
                        </>
                    )}
                    {selected && (
                        <div className="break-words rounded bg-slate-100 p-3 text-sm">
                            <p className="font-medium">{selected.name}</p>
                            {selected.email && <p>{selected.email}</p>}
                            {selected.phone && <p>{selected.phone}</p>}
                        </div>
                    )}
                    {form.errors.target_contact_id && (
                        <p role="alert" className="text-sm text-red-800">
                            {form.errors.target_contact_id}
                        </p>
                    )}
                    <div className="flex flex-wrap justify-end gap-2">
                        <button
                            type="button"
                            className="rounded border border-slate-500 px-3 py-2 text-sm"
                            onClick={() => dialog.current?.close()}
                        >
                            {text.cancel}
                        </button>
                        <button type="submit" className={crmButton} disabled={!selected || form.processing}>
                            {text.confirm}
                        </button>
                    </div>
                </form>
            </dialog>
        </>
    );
}
