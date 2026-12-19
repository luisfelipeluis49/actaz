import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useId, useState } from 'react';
import { contactMergeText as text } from '../../i18n/crm';
import { Button, Dialog } from '../ui';
import { crmButton, crmField } from './Fields';

interface Target {
    id: number;
    name: string;
    email: string | null;
    phone: string | null;
}

type MergeForm = InertiaFormProps<{ target_contact_id: string }>;

function useTargetSearch(contactId: number, form: MergeForm) {
    const [query, setQuery] = useState('');
    const [targets, setTargets] = useState<Target[]>([]);
    const [status, setStatus] = useState('');
    const [searching, setSearching] = useState(false);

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

    return { query, setQuery, targets, status, searching, search };
}

type Search = ReturnType<typeof useTargetSearch>;

function SearchForm({ search, form }: { search: Search; form: MergeForm }) {
    const searchId = useId();
    return (
        <form onSubmit={search.search} className="mt-4 space-y-2">
            <label htmlFor={searchId} className="block text-sm font-medium text-foreground">
                {text.searchLabel}
            </label>
            <div className="flex gap-2">
                <input
                    data-autofocus
                    id={searchId}
                    type="search"
                    required
                    maxLength={120}
                    value={search.query}
                    onChange={(event) => search.setQuery(event.target.value)}
                    className={`${crmField} min-w-0 flex-1`}
                />
                <button type="submit" className={crmButton} disabled={search.searching || form.processing}>
                    {text.search}
                </button>
            </div>
            <p role="status" className="text-sm text-foreground-muted">
                {search.status}
            </p>
        </form>
    );
}

function TargetChoice({ targets, form, selected }: { targets: Target[]; form: MergeForm; selected?: Target }) {
    const targetId = useId();
    return (
        <>
            {targets.length > 0 && (
                <>
                    <label htmlFor={targetId} className="block text-sm font-medium text-foreground">
                        {text.choose}
                    </label>
                    <select
                        id={targetId}
                        required
                        value={form.data.target_contact_id}
                        onChange={(event) => form.setData('target_contact_id', event.target.value)}
                        className={crmField}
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
                <div className="rounded-control border border-border bg-surface-subtle p-3 text-sm break-words">
                    <p className="font-medium">{selected.name}</p>
                    {selected.email && <p>{selected.email}</p>}
                    {selected.phone && <p>{selected.phone}</p>}
                </div>
            )}
            {form.errors.target_contact_id && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {form.errors.target_contact_id}
                </p>
            )}
        </>
    );
}

export default function ContactMergeDialog({ contactId }: { contactId: number }) {
    const [open, setOpen] = useState(false);
    const form = useForm({ target_contact_id: '' });
    const search = useTargetSearch(contactId, form);
    const selected = search.targets.find((target) => String(target.id) === form.data.target_contact_id);

    function merge(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        if (!selected) return;
        form.transform(() => ({ target_contact_id: selected.id }));
        form.post(`/erp/crm/contatos/${contactId}/mesclar`);
    }

    return (
        <>
            <button type="button" className={crmButton} onClick={() => setOpen(true)}>
                {text.open}
            </button>
            <Dialog open={open} onClose={() => setOpen(false)} title={text.open} closeOnBackdrop={false}>
                <p className="text-sm text-foreground">{text.notice}</p>
                <SearchForm search={search} form={form} />
                <form onSubmit={merge} className="mt-3 space-y-3">
                    <TargetChoice targets={search.targets} form={form} selected={selected} />
                    <div className="flex flex-wrap justify-end gap-2">
                        <Button variant="secondary" onClick={() => setOpen(false)}>
                            {text.cancel}
                        </Button>
                        <button type="submit" className={crmButton} disabled={!selected || form.processing}>
                            {text.confirm}
                        </button>
                    </div>
                </form>
            </Dialog>
        </>
    );
}
