import { Head, router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import { formatTimestampBR } from '../../../i18n/cases';
import { memoryPtBR as t } from '../../../i18n/memory';
import ErpLayout from '../../../layouts/ErpLayout';

interface MemoryRow {
    id: number;
    title: string;
    content: string;
    scope: 'firm' | 'personal';
    status: string;
    proposed_by_agent: string | null;
    created_at: string;
    can_manage: boolean;
}

interface Props {
    firm: { id: number; name: string };
    memories: MemoryRow[];
    proposals: MemoryRow[];
    can_manage: boolean;
}

const inputClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';
const buttonClass =
    'rounded-lg bg-indigo-700 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:cursor-not-allowed disabled:opacity-60';

export default function Memory({ firm, memories, proposals, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const createForm = useForm({ title: '', scope: 'firm', content: '' });
    const [editingId, setEditingId] = useState<number | null>(null);
    const editForm = useForm({ title: '', scope: 'firm', content: '' });

    const submitCreate = (event: FormEvent) => {
        event.preventDefault();
        createForm.post('/erp/juridico/memoria', {
            onSuccess: () => createForm.reset(),
        });
    };

    const startEdit = (row: MemoryRow) => {
        setEditingId(row.id);
        editForm.setData({ title: row.title, scope: row.scope, content: row.content });
    };

    const submitEdit = (event: FormEvent, id: number) => {
        event.preventDefault();
        editForm.put(`/erp/juridico/memoria/${id}`, {
            onSuccess: () => setEditingId(null),
        });
    };

    const removeEntry = (row: MemoryRow) => {
        if (window.confirm(t.removeConfirm(row.title))) {
            router.delete(`/erp/juridico/memoria/${row.id}`);
        }
    };

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />

            {typeof status === 'string' && (
                <div
                    role="status"
                    className="mb-5 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {status}
                </div>
            )}

            <div className="mb-6">
                <p className="max-w-3xl text-sm leading-6 text-slate-600">{t.pageDescription}</p>
            </div>

            {can_manage && (
                <section className="mb-8 rounded-xl border border-slate-200 bg-white p-5 shadow-xs">
                    <h2 className="mb-4 text-base font-semibold text-slate-900">{t.addTitle}</h2>
                    <form onSubmit={submitCreate} className="space-y-4">
                        <div className="grid gap-4 sm:grid-cols-3">
                            <div className="sm:col-span-2">
                                <label htmlFor="memory-title" className="mb-1 block text-sm font-medium text-slate-700">
                                    {t.titleLabel}
                                </label>
                                <input
                                    id="memory-title"
                                    type="text"
                                    required
                                    maxLength={160}
                                    value={createForm.data.title}
                                    placeholder={t.titlePlaceholder}
                                    onChange={(e) => createForm.setData('title', e.target.value)}
                                    className={inputClass}
                                />
                            </div>
                            <div>
                                <label htmlFor="memory-scope" className="mb-1 block text-sm font-medium text-slate-700">
                                    {t.scopeLabel}
                                </label>
                                <select
                                    id="memory-scope"
                                    value={createForm.data.scope}
                                    onChange={(e) => createForm.setData('scope', e.target.value)}
                                    className={inputClass}
                                >
                                    <option value="firm">{t.scopeFirm}</option>
                                    <option value="personal">{t.scopePersonal}</option>
                                </select>
                            </div>
                        </div>
                        <div>
                            <label htmlFor="memory-content" className="mb-1 block text-sm font-medium text-slate-700">
                                {t.contentLabel}
                            </label>
                            <textarea
                                id="memory-content"
                                required
                                rows={3}
                                maxLength={4000}
                                value={createForm.data.content}
                                placeholder={t.contentPlaceholder}
                                onChange={(e) => createForm.setData('content', e.target.value)}
                                className={inputClass}
                            />
                        </div>
                        <button type="submit" disabled={createForm.processing} className={buttonClass}>
                            {createForm.processing ? t.saving : t.save}
                        </button>
                    </form>
                </section>
            )}

            <section className="mb-8 rounded-xl border border-slate-200 bg-white p-5 shadow-xs">
                <h2 className="mb-4 text-base font-semibold text-slate-900">{t.proposalsTitle}</h2>
                {proposals.length === 0 ? (
                    <p className="text-sm text-slate-500">{t.proposalsEmpty}</p>
                ) : (
                    <ul className="divide-y divide-slate-200">
                        {proposals.map((item) => (
                            <li key={item.id} className="py-4 first:pt-0 last:pb-0">
                                <div className="flex flex-wrap items-start justify-between gap-4">
                                    <div className="min-w-0 flex-1">
                                        <div className="flex items-center gap-2">
                                            <span className="font-medium text-slate-900">{item.title}</span>
                                            <span className="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-800">
                                                {item.scope === 'firm' ? t.scopeFirm : t.scopePersonal}
                                            </span>
                                        </div>
                                        {item.proposed_by_agent && (
                                            <p className="mt-0.5 text-xs text-slate-500">
                                                {t.proposedBy(item.proposed_by_agent)} ·{' '}
                                                {formatTimestampBR(item.created_at)}
                                            </p>
                                        )}
                                        <p className="mt-2 whitespace-pre-wrap text-sm text-slate-700">
                                            {item.content}
                                        </p>
                                    </div>
                                    {item.can_manage && (
                                        <div className="flex gap-2">
                                            <button
                                                type="button"
                                                onClick={() =>
                                                    router.post(`/erp/juridico/memoria/${item.id}/aprovacao`)
                                                }
                                                className="rounded-lg bg-emerald-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-800"
                                            >
                                                {t.approve}
                                            </button>
                                            <button
                                                type="button"
                                                onClick={() => router.post(`/erp/juridico/memoria/${item.id}/rejeicao`)}
                                                className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-50"
                                            >
                                                {t.reject}
                                            </button>
                                        </div>
                                    )}
                                </div>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-xs">
                <h2 className="mb-4 text-base font-semibold text-slate-900">{t.approvedTitle}</h2>
                {memories.length === 0 ? (
                    <p className="text-sm text-slate-500">{t.approvedEmpty}</p>
                ) : (
                    <ul className="divide-y divide-slate-200">
                        {memories.map((item) => (
                            <li key={item.id} className="py-4 first:pt-0 last:pb-0">
                                {editingId === item.id ? (
                                    <form onSubmit={(e) => submitEdit(e, item.id)} className="space-y-3">
                                        <div className="grid gap-3 sm:grid-cols-3">
                                            <input
                                                type="text"
                                                required
                                                maxLength={160}
                                                value={editForm.data.title}
                                                onChange={(e) => editForm.setData('title', e.target.value)}
                                                className={`${inputClass} sm:col-span-2`}
                                            />
                                            <select
                                                value={editForm.data.scope}
                                                onChange={(e) => editForm.setData('scope', e.target.value)}
                                                className={inputClass}
                                            >
                                                <option value="firm">{t.scopeFirm}</option>
                                                <option value="personal">{t.scopePersonal}</option>
                                            </select>
                                        </div>
                                        <textarea
                                            required
                                            rows={3}
                                            maxLength={4000}
                                            value={editForm.data.content}
                                            onChange={(e) => editForm.setData('content', e.target.value)}
                                            className={inputClass}
                                        />
                                        <div className="flex gap-2">
                                            <button
                                                type="submit"
                                                disabled={editForm.processing}
                                                className={buttonClass}
                                            >
                                                {t.saveChanges}
                                            </button>
                                            <button
                                                type="button"
                                                onClick={() => setEditingId(null)}
                                                className="rounded-lg border border-slate-300 px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
                                            >
                                                {t.cancel}
                                            </button>
                                        </div>
                                    </form>
                                ) : (
                                    <div className="flex flex-wrap items-start justify-between gap-4">
                                        <div className="min-w-0 flex-1">
                                            <div className="flex items-center gap-2">
                                                <span className="font-medium text-slate-900">{item.title}</span>
                                                <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-700">
                                                    {item.scope === 'firm' ? t.scopeFirm : t.scopePersonal}
                                                </span>
                                            </div>
                                            <p className="mt-1 text-xs text-slate-500">
                                                {formatTimestampBR(item.created_at)}
                                            </p>
                                            <p className="mt-2 whitespace-pre-wrap text-sm text-slate-700">
                                                {item.content}
                                            </p>
                                        </div>
                                        {item.can_manage && (
                                            <div className="flex gap-2">
                                                <button
                                                    type="button"
                                                    onClick={() => startEdit(item)}
                                                    className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-50"
                                                >
                                                    {t.edit}
                                                </button>
                                                <button
                                                    type="button"
                                                    onClick={() => removeEntry(item)}
                                                    className="rounded-lg border border-rose-200 px-3 py-1.5 text-xs font-semibold text-rose-700 hover:bg-rose-50"
                                                >
                                                    {t.remove}
                                                </button>
                                            </div>
                                        )}
                                    </div>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </ErpLayout>
    );
}
