import { Head, router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatTimestampBR } from '../../../i18n/cases';
import { connectorsPtBR as t } from '../../../i18n/connectors';
import { formatVaultSizeBR, vaultPtBR } from '../../../i18n/vault';

interface ExternalDrive {
    id: string;
    name: string;
    drive_type: string;
}

interface ExternalItem {
    drive_id: string;
    item_id: string;
    name: string;
    path: string;
    is_folder: boolean;
    mime_type: string | null;
    size_bytes: number | null;
    etag: string | null;
    modified_at: string | null;
}

interface Props {
    firm: { id: number; name: string };
    configured: boolean;
    connection_status: 'disconnected' | 'connected' | 'reconnect_required';
    account_label: string | null;
    drives: ExternalDrive[];
    items: ExternalItem[];
    selected_drive_id: string | null;
    selected_folder_id: string | null;
    search_query: string | null;
    browse_error: string | null;
    can_import: boolean;
    cases: { id: number; label: string }[];
    contacts: { id: number; name: string }[];
    kinds: string[];
}

const inputClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';
const buttonClass =
    'rounded-lg bg-indigo-700 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:cursor-not-allowed disabled:opacity-60';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

export default function ExternalFiles({
    firm,
    configured,
    connection_status,
    account_label,
    drives,
    items,
    selected_drive_id,
    search_query,
    browse_error,
    can_import,
    cases,
    contacts,
    kinds,
}: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const [searchText, setSearchText] = useState(search_query ?? '');
    const [selectedItem, setSelectedItem] = useState<ExternalItem | null>(null);
    const importForm = useForm({
        drive_id: '',
        item_id: '',
        title: '',
        kind: 'other',
        legal_case_id: '',
        contact_id: '',
    });

    const navigateBrowse = (params: { drive_id?: string; folder_id?: string; q?: string }) => {
        router.get('/erp/juridico/arquivos-externos', params, { preserveState: false });
    };

    const handleSearch = (event: FormEvent) => {
        event.preventDefault();
        navigateBrowse({
            drive_id: selected_drive_id ?? undefined,
            q: searchText.trim() || undefined,
        });
    };

    const startImport = (item: ExternalItem) => {
        setSelectedItem(item);
        importForm.setData({
            drive_id: item.drive_id,
            item_id: item.item_id,
            title: item.name.slice(0, 255),
            kind: 'other',
            legal_case_id: '',
            contact_id: '',
        });
    };

    const submitImport = (event: FormEvent) => {
        event.preventDefault();
        importForm.post('/erp/juridico/arquivos-externos/importar', {
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onSuccess: () => {
                setSelectedItem(null);
                importForm.reset();
            },
        });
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

            {!configured ? (
                <section className="max-w-2xl rounded-xl border border-amber-200 bg-amber-50 p-6">
                    <h2 className="text-base font-semibold text-amber-950">{t.notConfiguredTitle}</h2>
                    <p className="mt-2 text-sm text-amber-900">{t.notConfiguredDescription}</p>
                </section>
            ) : connection_status !== 'connected' ? (
                <section className="max-w-2xl rounded-xl border border-slate-200 bg-white p-6">
                    <h2 className="text-base font-semibold text-slate-900">
                        {connection_status === 'reconnect_required' ? t.reconnectTitle : t.disconnectedTitle}
                    </h2>
                    <p className="mt-2 text-sm text-slate-700">
                        {connection_status === 'reconnect_required'
                            ? t.reconnectDescription
                            : t.disconnectedDescription}
                    </p>
                    <button
                        type="button"
                        onClick={() => router.post('/erp/juridico/arquivos-externos/conectar')}
                        className={`mt-4 ${buttonClass}`}
                    >
                        {connection_status === 'reconnect_required' ? t.reconnectAction : t.connectAction}
                    </button>
                </section>
            ) : (
                <div className="space-y-6">
                    <section className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-slate-200 bg-white px-5 py-4">
                        <div className="text-sm text-slate-800">
                            <span className="font-medium">
                                {account_label ? t.connectedAs(account_label) : t.connectedGeneric}
                            </span>
                        </div>
                        <button
                            type="button"
                            onClick={() => router.post('/erp/juridico/arquivos-externos/desconectar')}
                            className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50"
                        >
                            {t.disconnectAction}
                        </button>
                    </section>

                    <section className="rounded-xl border border-slate-200 bg-white p-5">
                        <form onSubmit={handleSearch} className="flex flex-wrap items-end gap-3">
                            <div className="min-w-[200px]">
                                <label htmlFor="drive-select" className="mb-1 block text-xs font-medium text-slate-700">
                                    {t.drivesLabel}
                                </label>
                                <select
                                    id="drive-select"
                                    value={selected_drive_id ?? ''}
                                    onChange={(e) =>
                                        navigateBrowse({
                                            drive_id: e.target.value || undefined,
                                            q: searchText.trim() || undefined,
                                        })
                                    }
                                    className={inputClass}
                                >
                                    <option value="">{t.allDrives}</option>
                                    {drives.map((drive) => (
                                        <option key={drive.id} value={drive.id}>
                                            {drive.name}
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <div className="min-w-[240px] flex-1">
                                <label htmlFor="search-input" className="mb-1 block text-xs font-medium text-slate-700">
                                    {t.searchAction}
                                </label>
                                <input
                                    id="search-input"
                                    type="search"
                                    value={searchText}
                                    onChange={(e) => setSearchText(e.target.value)}
                                    placeholder={t.searchPlaceholder}
                                    className={inputClass}
                                />
                            </div>
                            <button type="submit" className={buttonClass}>
                                {t.searchAction}
                            </button>
                            {search_query && (
                                <button
                                    type="button"
                                    onClick={() => {
                                        setSearchText('');
                                        navigateBrowse({ drive_id: selected_drive_id ?? undefined });
                                    }}
                                    className="rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-700 hover:bg-slate-50"
                                >
                                    {t.clearSearch}
                                </button>
                            )}
                        </form>

                        {browse_error && (
                            <p role="alert" className="mt-4 text-sm text-red-700">
                                {browse_error}
                            </p>
                        )}

                        <div className="mt-5 divide-y divide-slate-200">
                            {items.length === 0 ? (
                                <p className="py-6 text-sm text-slate-600">{t.emptyItems}</p>
                            ) : (
                                items.map((item) => (
                                    <div
                                        key={`${item.drive_id}:${item.item_id}`}
                                        className="flex flex-wrap items-center justify-between gap-4 py-3"
                                    >
                                        <div className="min-w-0 flex-1">
                                            <div className="flex items-center gap-2">
                                                <span className="rounded bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-700">
                                                    {item.is_folder ? t.folderBadge : t.fileBadge}
                                                </span>
                                                <span className="truncate text-sm font-medium text-slate-900">
                                                    {item.name}
                                                </span>
                                            </div>
                                            <p className="mt-0.5 truncate text-xs text-slate-500">
                                                {item.path}
                                                {item.size_bytes != null && !item.is_folder
                                                    ? ` · ${formatVaultSizeBR(item.size_bytes)}`
                                                    : ''}
                                                {item.modified_at ? ` · ${formatTimestampBR(item.modified_at)}` : ''}
                                            </p>
                                        </div>
                                        <div className="flex items-center gap-2">
                                            {item.is_folder ? (
                                                <button
                                                    type="button"
                                                    onClick={() =>
                                                        navigateBrowse({
                                                            drive_id: item.drive_id,
                                                            folder_id: item.item_id,
                                                        })
                                                    }
                                                    className="rounded-lg border border-slate-300 px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50"
                                                >
                                                    {t.openFolder}
                                                </button>
                                            ) : (
                                                can_import && (
                                                    <button
                                                        type="button"
                                                        onClick={() => startImport(item)}
                                                        className="rounded-lg border border-indigo-700 px-3 py-1.5 text-sm font-semibold text-indigo-800 hover:bg-indigo-50"
                                                    >
                                                        {t.selectForImport}
                                                    </button>
                                                )
                                            )}
                                        </div>
                                    </div>
                                ))
                            )}
                        </div>
                    </section>

                    {selectedItem && can_import && (
                        <section className="max-w-2xl rounded-xl border border-indigo-200 bg-white p-6">
                            <h2 className="text-base font-semibold text-slate-900">{t.importTitle}</h2>
                            <p className="mt-1 text-xs text-slate-600">{selectedItem.path}</p>
                            <form onSubmit={submitImport} className="mt-4 space-y-4">
                                <div>
                                    <label
                                        htmlFor="import-title"
                                        className="mb-1 block text-sm font-medium text-slate-800"
                                    >
                                        {t.documentTitle}
                                    </label>
                                    <input
                                        id="import-title"
                                        type="text"
                                        value={importForm.data.title}
                                        onChange={(e) => importForm.setData('title', e.target.value)}
                                        className={inputClass}
                                        required
                                    />
                                    {importForm.errors.title && (
                                        <p role="alert" className="mt-1 text-sm text-red-700">
                                            {importForm.errors.title}
                                        </p>
                                    )}
                                </div>
                                <div className="grid gap-4 sm:grid-cols-3">
                                    <div>
                                        <label
                                            htmlFor="import-kind"
                                            className="mb-1 block text-sm font-medium text-slate-800"
                                        >
                                            {t.documentKind}
                                        </label>
                                        <select
                                            id="import-kind"
                                            value={importForm.data.kind}
                                            onChange={(e) => importForm.setData('kind', e.target.value)}
                                            className={inputClass}
                                        >
                                            {kinds.map((kind) => (
                                                <option key={kind} value={kind}>
                                                    {vaultPtBR.kindLabels[kind] ?? kind}
                                                </option>
                                            ))}
                                        </select>
                                    </div>
                                    <div>
                                        <label
                                            htmlFor="import-case"
                                            className="mb-1 block text-sm font-medium text-slate-800"
                                        >
                                            {t.linkedCase}
                                        </label>
                                        <select
                                            id="import-case"
                                            value={importForm.data.legal_case_id}
                                            onChange={(e) => importForm.setData('legal_case_id', e.target.value)}
                                            className={inputClass}
                                        >
                                            <option value="">{t.noLink}</option>
                                            {cases.map((c) => (
                                                <option key={c.id} value={String(c.id)}>
                                                    {c.label}
                                                </option>
                                            ))}
                                        </select>
                                    </div>
                                    <div>
                                        <label
                                            htmlFor="import-contact"
                                            className="mb-1 block text-sm font-medium text-slate-800"
                                        >
                                            {t.linkedContact}
                                        </label>
                                        <select
                                            id="import-contact"
                                            value={importForm.data.contact_id}
                                            onChange={(e) => importForm.setData('contact_id', e.target.value)}
                                            className={inputClass}
                                        >
                                            <option value="">{t.noLink}</option>
                                            {contacts.map((c) => (
                                                <option key={c.id} value={String(c.id)}>
                                                    {c.name}
                                                </option>
                                            ))}
                                        </select>
                                    </div>
                                </div>
                                {importForm.errors.item_id && (
                                    <p role="alert" className="text-sm text-red-700">
                                        {importForm.errors.item_id}
                                    </p>
                                )}
                                <div className="flex items-center gap-3">
                                    <button type="submit" disabled={importForm.processing} className={buttonClass}>
                                        {importForm.processing ? t.importing : t.importSubmit}
                                    </button>
                                    <button
                                        type="button"
                                        onClick={() => setSelectedItem(null)}
                                        className="rounded-lg border border-slate-300 px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
                                    >
                                        {t.cancelImport}
                                    </button>
                                </div>
                            </form>
                        </section>
                    )}
                </div>
            )}
        </ErpLayout>
    );
}
