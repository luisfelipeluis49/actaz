import { Head, router, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { documentTemplatesPtBR as t } from '../../../i18n/document-templates';

interface ClauseRow {
    id: number;
    category: string;
    title: string;
    tags: string;
    applies_to: string | null;
    active: boolean;
    revision: number;
    body: string | null;
    version_number: number | null;
    starter: boolean;
}

interface TemplateVersionRow {
    id: number;
    version_number: number;
    published: boolean;
    change_note: string | null;
}

interface TemplateRow {
    id: number;
    name: string;
    document_type: string;
    restricted: boolean;
    revision: number;
    published_version_id: number | null;
    source: string | null;
    versions: TemplateVersionRow[];
    starter: boolean;
}

interface Props {
    firm: { id: number; name: string };
    clauses: ClauseRow[];
    templates: TemplateRow[];
    categories: string[];
    document_types: string[];
    fields: { name: string; label: string; source: string }[];
    can_manage: boolean;
    can_generate: boolean;
}

const inputClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';
const buttonClass =
    'rounded-lg bg-indigo-700 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:cursor-not-allowed disabled:opacity-60';
const secondaryButtonClass =
    'rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm font-semibold text-slate-800 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

function send(url: string, data: Record<string, string | number | boolean | null>) {
    router.post(url, data, {
        preserveScroll: true,
        headers: { 'X-XSRF-TOKEN': xsrfToken() },
    });
}

export default function DocumentTemplates({
    firm,
    clauses,
    templates,
    categories,
    document_types,
    fields,
    can_manage,
    can_generate,
}: Props) {
    const { status, errors: pageErrors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const [newClause, setNewClause] = useState({
        category: categories[0] ?? 'outros',
        title: '',
        body: '',
        tags: '',
        applies_to: '',
        change_note: '',
    });
    const [newTemplate, setNewTemplate] = useState({
        name: '',
        document_type: document_types[0] ?? 'other',
        restricted: false,
        source: '',
        change_note: '',
    });
    const [clauseDrafts, setClauseDrafts] = useState<Record<number, string>>({});
    const [templateDrafts, setTemplateDrafts] = useState<Record<number, string>>({});

    const submitNewClause = (event: FormEvent) => {
        event.preventDefault();
        send('/erp/juridico/modelos/clausulas', newClause);
        setNewClause({ ...newClause, title: '', body: '', tags: '', applies_to: '', change_note: '' });
    };

    const submitNewTemplate = (event: FormEvent) => {
        event.preventDefault();
        send('/erp/juridico/modelos', newTemplate);
        setNewTemplate({ ...newTemplate, name: '', source: '', change_note: '' });
    };

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />

            <header className="mb-6">
                <h1 className="text-2xl font-semibold text-slate-900">{t.pageTitle}</h1>
                <p className="mt-1 text-sm text-slate-600">{t.pageDescription}</p>
            </header>

            {typeof status === 'string' && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-900"
                >
                    {status}
                </div>
            )}
            {pageErrors &&
                Object.values(pageErrors).map((message) => (
                    <div
                        key={message}
                        role="alert"
                        className="mb-4 rounded-lg border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-900"
                    >
                        {message}
                    </div>
                ))}

            {can_manage && (
                <section className="mb-8 rounded-xl border border-amber-300 bg-amber-50 p-4">
                    <p className="text-sm text-amber-900">
                        <strong>{t.starterNotice}.</strong> Os modelos iniciais são pontos de partida neutros, não
                        pareceres jurídicos.
                    </p>
                    <button
                        type="button"
                        className={`${secondaryButtonClass} mt-3`}
                        onClick={() => send('/erp/juridico/modelos/carregar-iniciais', {})}
                    >
                        {t.starterLoad}
                    </button>
                </section>
            )}

            <section aria-labelledby="fields-title" className="mb-8">
                <h2 id="fields-title" className="text-lg font-semibold text-slate-900">
                    {t.fieldsTitle}
                </h2>
                <p className="mt-1 text-sm text-slate-600">{t.fieldsHelp}</p>
                <ul className="mt-2 grid gap-1 text-sm text-slate-700 sm:grid-cols-2">
                    {fields.map((field) => (
                        <li key={field.name}>
                            <code className="rounded bg-slate-100 px-1">{`{{${field.name}}}`}</code> {field.label}
                            <span className="text-slate-500"> — {field.source}</span>
                        </li>
                    ))}
                </ul>
            </section>

            {can_manage && (
                <section aria-labelledby="clauses-title" className="mb-10">
                    <h2 id="clauses-title" className="text-lg font-semibold text-slate-900">
                        {t.clausesTitle}
                    </h2>

                    <div className="mt-4 space-y-4">
                        {clauses.length === 0 && <p className="text-sm text-slate-600">{t.clausesEmpty}</p>}
                        {clauses.map((clause) => (
                            <article key={clause.id} className="rounded-xl border border-slate-200 bg-white p-4">
                                <header className="flex flex-wrap items-center gap-2">
                                    <h3 className="font-semibold text-slate-900">{clause.title}</h3>
                                    <span className="rounded bg-slate-100 px-2 py-0.5 text-xs text-slate-700">
                                        {t.categoryLabels[clause.category] ?? clause.category}
                                    </span>
                                    {clause.version_number !== null && (
                                        <span className="text-xs text-slate-600">
                                            {t.clauseVersion(clause.version_number)}
                                        </span>
                                    )}
                                    {clause.starter && (
                                        <span className="rounded bg-amber-100 px-2 py-0.5 text-xs text-amber-900">
                                            {t.starterBadge}
                                        </span>
                                    )}
                                    {!clause.active && (
                                        <span className="text-xs font-semibold text-rose-800">{t.clauseInactive}</span>
                                    )}
                                    <span className="text-xs text-slate-500">ID {clause.id}</span>
                                </header>
                                <p className="mt-2 whitespace-pre-wrap text-sm text-slate-800">{clause.body}</p>
                                <div className="mt-3 flex flex-wrap gap-2">
                                    <button
                                        type="button"
                                        className={secondaryButtonClass}
                                        onClick={() =>
                                            send(`/erp/juridico/modelos/clausulas/${clause.id}/ativo`, {
                                                expected_revision: clause.revision,
                                                active: !clause.active,
                                            })
                                        }
                                    >
                                        {clause.active ? t.clauseDeactivate : t.clauseActivate}
                                    </button>
                                </div>
                                <form
                                    className="mt-3 space-y-2"
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        const body = clauseDrafts[clause.id] ?? clause.body ?? '';
                                        send(`/erp/juridico/modelos/clausulas/${clause.id}/versoes`, {
                                            expected_revision: clause.revision,
                                            category: clause.category,
                                            title: clause.title,
                                            tags: clause.tags,
                                            applies_to: clause.applies_to ?? '',
                                            body,
                                            change_note: '',
                                        });
                                    }}
                                >
                                    <label className="block text-sm font-medium text-slate-800">
                                        {t.body}
                                        <textarea
                                            className={`${inputClass} mt-1`}
                                            rows={3}
                                            value={clauseDrafts[clause.id] ?? clause.body ?? ''}
                                            onChange={(event) =>
                                                setClauseDrafts({ ...clauseDrafts, [clause.id]: event.target.value })
                                            }
                                        />
                                    </label>
                                    <button type="submit" className={secondaryButtonClass}>
                                        {t.clauseNewVersion}
                                    </button>
                                </form>
                            </article>
                        ))}
                    </div>

                    <form
                        onSubmit={submitNewClause}
                        className="mt-6 space-y-3 rounded-xl border border-dashed border-slate-300 bg-slate-50 p-4"
                    >
                        <h3 className="font-semibold text-slate-900">{t.clauseNew}</h3>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <label className="block text-sm font-medium text-slate-800">
                                {t.category}
                                <select
                                    className={`${inputClass} mt-1`}
                                    value={newClause.category}
                                    onChange={(e) => setNewClause({ ...newClause, category: e.target.value })}
                                >
                                    {categories.map((category) => (
                                        <option key={category} value={category}>
                                            {t.categoryLabels[category] ?? category}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            <label className="block text-sm font-medium text-slate-800">
                                {t.clauseTitle}
                                <input
                                    className={`${inputClass} mt-1`}
                                    value={newClause.title}
                                    onChange={(e) => setNewClause({ ...newClause, title: e.target.value })}
                                    required
                                />
                            </label>
                            <label className="block text-sm font-medium text-slate-800">
                                {t.tags}
                                <input
                                    className={`${inputClass} mt-1`}
                                    value={newClause.tags}
                                    onChange={(e) => setNewClause({ ...newClause, tags: e.target.value })}
                                />
                            </label>
                            <label className="block text-sm font-medium text-slate-800">
                                {t.appliesTo}
                                <input
                                    className={`${inputClass} mt-1`}
                                    value={newClause.applies_to}
                                    onChange={(e) => setNewClause({ ...newClause, applies_to: e.target.value })}
                                />
                            </label>
                        </div>
                        <label className="block text-sm font-medium text-slate-800">
                            {t.body}
                            <textarea
                                className={`${inputClass} mt-1`}
                                rows={4}
                                value={newClause.body}
                                onChange={(e) => setNewClause({ ...newClause, body: e.target.value })}
                                required
                            />
                        </label>
                        <button type="submit" className={buttonClass}>
                            {t.save}
                        </button>
                    </form>
                </section>
            )}

            <section aria-labelledby="templates-title">
                <h2 id="templates-title" className="text-lg font-semibold text-slate-900">
                    {t.templatesTitle}
                </h2>

                <div className="mt-4 space-y-4">
                    {templates.length === 0 && <p className="text-sm text-slate-600">{t.templatesEmpty}</p>}
                    {templates.map((template) => {
                        const live = template.published_version_id !== null;
                        return (
                            <article key={template.id} className="rounded-xl border border-slate-200 bg-white p-4">
                                <header className="flex flex-wrap items-center gap-2">
                                    <h3 className="font-semibold text-slate-900">{template.name}</h3>
                                    <span className="rounded bg-slate-100 px-2 py-0.5 text-xs text-slate-700">
                                        {t.kindLabels[template.document_type] ?? template.document_type}
                                    </span>
                                    {template.starter && (
                                        <span className="rounded bg-amber-100 px-2 py-0.5 text-xs text-amber-900">
                                            {t.starterBadge}
                                        </span>
                                    )}
                                    {template.restricted && (
                                        <span className="text-xs text-slate-700">{t.templateRestricted}</span>
                                    )}
                                    <span
                                        className={`text-xs font-semibold ${live ? 'text-emerald-800' : 'text-slate-600'}`}
                                    >
                                        {live ? t.templateLive : t.templateNotPublished}
                                    </span>
                                </header>

                                <div className="mt-3 flex flex-wrap gap-2">
                                    {can_generate && live && (
                                        <a className={buttonClass} href={`/erp/juridico/modelos/${template.id}/gerar`}>
                                            {t.templateGenerate}
                                        </a>
                                    )}
                                    {can_manage && live && (
                                        <button
                                            type="button"
                                            className={secondaryButtonClass}
                                            onClick={() => {
                                                if (window.confirm(t.confirmUnpublish)) {
                                                    send(`/erp/juridico/modelos/${template.id}/despublicar`, {
                                                        expected_revision: template.revision,
                                                    });
                                                }
                                            }}
                                        >
                                            {t.templateUnpublish}
                                        </button>
                                    )}
                                </div>

                                {can_manage && (
                                    <>
                                        <h4 className="mt-4 text-sm font-semibold text-slate-900">
                                            {t.templateVersionsTitle}
                                        </h4>
                                        <ul className="mt-2 space-y-2 text-sm">
                                            {template.versions.map((version) => (
                                                <li key={version.id} className="flex flex-wrap items-center gap-2">
                                                    <span>
                                                        v{version.version_number}{' '}
                                                        <span className="text-slate-600">
                                                            ({version.published ? t.publishedVersion : t.draftVersion})
                                                        </span>
                                                    </span>
                                                    {version.change_note && (
                                                        <span className="text-slate-600">{version.change_note}</span>
                                                    )}
                                                    {!version.published && (
                                                        <button
                                                            type="button"
                                                            className={secondaryButtonClass}
                                                            onClick={() =>
                                                                send(`/erp/juridico/modelos/${template.id}/publicar`, {
                                                                    expected_revision: template.revision,
                                                                    version_id: version.id,
                                                                })
                                                            }
                                                        >
                                                            {t.templatePublish}
                                                        </button>
                                                    )}
                                                </li>
                                            ))}
                                        </ul>
                                        <form
                                            className="mt-3 space-y-2"
                                            onSubmit={(event) => {
                                                event.preventDefault();
                                                send(`/erp/juridico/modelos/${template.id}/versoes`, {
                                                    expected_revision: template.revision,
                                                    name: template.name,
                                                    document_type: template.document_type,
                                                    restricted: template.restricted,
                                                    source: templateDrafts[template.id] ?? template.source ?? '',
                                                    change_note: '',
                                                });
                                            }}
                                        >
                                            <label className="block text-sm font-medium text-slate-800">
                                                {t.source}
                                                <textarea
                                                    className={`${inputClass} mt-1 font-mono`}
                                                    rows={8}
                                                    value={templateDrafts[template.id] ?? template.source ?? ''}
                                                    onChange={(event) =>
                                                        setTemplateDrafts({
                                                            ...templateDrafts,
                                                            [template.id]: event.target.value,
                                                        })
                                                    }
                                                />
                                            </label>
                                            <button type="submit" className={secondaryButtonClass}>
                                                {t.templateNewVersion}
                                            </button>
                                        </form>
                                    </>
                                )}
                            </article>
                        );
                    })}
                </div>

                {can_manage && (
                    <form
                        onSubmit={submitNewTemplate}
                        className="mt-6 space-y-3 rounded-xl border border-dashed border-slate-300 bg-slate-50 p-4"
                    >
                        <h3 className="font-semibold text-slate-900">{t.templateNew}</h3>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <label className="block text-sm font-medium text-slate-800">
                                {t.name}
                                <input
                                    className={`${inputClass} mt-1`}
                                    value={newTemplate.name}
                                    onChange={(e) => setNewTemplate({ ...newTemplate, name: e.target.value })}
                                    required
                                />
                            </label>
                            <label className="block text-sm font-medium text-slate-800">
                                {t.documentType}
                                <select
                                    className={`${inputClass} mt-1`}
                                    value={newTemplate.document_type}
                                    onChange={(e) => setNewTemplate({ ...newTemplate, document_type: e.target.value })}
                                >
                                    {document_types.map((kind) => (
                                        <option key={kind} value={kind}>
                                            {t.kindLabels[kind] ?? kind}
                                        </option>
                                    ))}
                                </select>
                            </label>
                        </div>
                        <label className="flex items-center gap-2 text-sm text-slate-800">
                            <input
                                type="checkbox"
                                checked={newTemplate.restricted}
                                onChange={(e) => setNewTemplate({ ...newTemplate, restricted: e.target.checked })}
                            />
                            {t.restrictedLabel}
                        </label>
                        <label className="block text-sm font-medium text-slate-800">
                            {t.source}
                            <textarea
                                className={`${inputClass} mt-1 font-mono`}
                                rows={8}
                                value={newTemplate.source}
                                onChange={(e) => setNewTemplate({ ...newTemplate, source: e.target.value })}
                                required
                            />
                        </label>
                        <button type="submit" className={buttonClass}>
                            {t.save}
                        </button>
                    </form>
                )}
            </section>
        </ErpLayout>
    );
}
