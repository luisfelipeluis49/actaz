import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { contactMergeText as text } from '../../../i18n/crm-contact';
import { Lively } from '../../motion';
import { Avatar, Button, Dialog, FormField, Input } from '../../ui';

interface Target {
    id: number;
    name: string;
    email: string | null;
    phone: string | null;
}

type MergeForm = InertiaFormProps<{ target_contact_id: string }>;
type Submit = FormEvent<HTMLFormElement>;

const MERGE_FORM = 'merge-form';

function useTargetSearch(contactId: number, form: MergeForm) {
    const [query, setQuery] = useState('');
    const [targets, setTargets] = useState<Target[]>([]);
    const [status, setStatus] = useState('');
    const [searching, setSearching] = useState(false);

    async function search(event: Submit) {
        event.preventDefault();
        form.resetAndClearErrors();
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
            setTargets([]);
            setStatus(text.failed);
        } finally {
            setSearching(false);
        }
    }

    return { query, setQuery, targets, status, searching, search };
}

type Search = ReturnType<typeof useTargetSearch>;

function SearchForm({ search }: { search: Search }) {
    return (
        <form onSubmit={search.search}>
            <FormField label={text.searchLabel} hint={text.searchHint}>
                <div className="flex gap-2">
                    <Input
                        data-autofocus
                        type="search"
                        required
                        maxLength={120}
                        value={search.query}
                        onChange={(event) => search.setQuery(event.target.value)}
                    />
                    <Button type="submit" variant="secondary" loading={search.searching}>
                        {text.search}
                    </Button>
                </div>
            </FormField>
            <p role="status" className="mt-2 text-sm text-foreground-muted empty:hidden">
                {search.status}
            </p>
        </form>
    );
}

function TargetRow({ target, form }: { target: Target; form: MergeForm }) {
    const value = String(target.id);
    return (
        <li>
            <label className="flex cursor-pointer items-center gap-3 rounded-control border border-border px-3 py-2.5 transition-colors hover:bg-surface-subtle has-checked:border-primary has-checked:bg-surface-subtle has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-ring">
                <input
                    type="radio"
                    name="target_contact_id"
                    value={value}
                    checked={form.data.target_contact_id === value}
                    onChange={() => form.setData('target_contact_id', value)}
                    className="size-4 shrink-0 accent-primary outline-none"
                />
                <Avatar name={target.name} size="md" />
                <span className="min-w-0 text-sm [overflow-wrap:anywhere]">
                    <span className="block font-medium text-foreground">{target.name}</span>
                    <span className="block text-xs text-foreground-muted">
                        {[target.email, target.phone].filter(Boolean).join(' · ')}
                    </span>
                </span>
            </label>
        </li>
    );
}

function Targets({
    targets,
    form,
    onSubmit,
}: {
    targets: Target[];
    form: MergeForm;
    onSubmit: (event: Submit) => void;
}) {
    return (
        <form id={MERGE_FORM} onSubmit={onSubmit} aria-label={text.choose}>
            <Lively className="relative space-y-2">
                {targets.map((target) => (
                    <TargetRow key={target.id} target={target} form={form} />
                ))}
            </Lively>
            {form.errors.target_contact_id && (
                <p role="alert" className="mt-2 text-sm font-medium text-danger">
                    {form.errors.target_contact_id}
                </p>
            )}
        </form>
    );
}

/** Moves everything of this contact to another one. The search comes first, then the choice. */
export function MergeDialog({ contactId, open, onClose }: { contactId: number; open: boolean; onClose: () => void }) {
    const form = useForm({ target_contact_id: '' });
    const search = useTargetSearch(contactId, form);
    const chosen = search.targets.find((target) => String(target.id) === form.data.target_contact_id);
    const merge = (event: Submit) => {
        event.preventDefault();
        if (!chosen) return;
        form.transform(() => ({ target_contact_id: chosen.id }));
        form.post(`/erp/crm/contatos/${contactId}/mesclar`);
    };
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                {text.cancel}
            </Button>
            <Button type="submit" form={MERGE_FORM} disabled={!chosen} loading={form.processing}>
                {text.confirm}
            </Button>
        </>
    );
    return (
        <Dialog open={open} onClose={onClose} title={text.open} closeOnBackdrop={false} footer={footer}>
            <div className="space-y-4">
                <p className="text-sm text-foreground">{text.notice}</p>
                <SearchForm search={search} />
                <Targets targets={search.targets} form={form} onSubmit={merge} />
            </div>
        </Dialog>
    );
}
