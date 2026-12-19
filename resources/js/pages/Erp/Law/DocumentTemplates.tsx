import { Head, usePage } from '@inertiajs/react';

import { Notice } from '../../../components/law/tools/Notice';
import { ClauseSection } from '../../../components/law/tools/templates/ClauseSection';
import { NewTemplateForm } from '../../../components/law/tools/templates/NewTemplateForm';
import { type ClauseRow, send, type TemplateRow } from '../../../components/law/tools/templates/shared';
import { TemplateCard, type TemplatePerms } from '../../../components/law/tools/templates/TemplateCard';
import { Button } from '../../../components/ui';
import { documentTemplatesPtBR as t } from '../../../i18n/document-templates';
import ErpLayout from '../../../layouts/ErpLayout';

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

function PageNotices() {
    const { status, errors: pageErrors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    return (
        <>
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-4">
                    {status}
                </Notice>
            )}
            {pageErrors &&
                Object.values(pageErrors).map((message) => (
                    <Notice key={message} tone="danger" role="alert" className="mb-4">
                        {message}
                    </Notice>
                ))}
        </>
    );
}

function StarterNotice() {
    return (
        <section className="mb-8 rounded-card border border-warning/40 bg-warning-subtle p-4">
            <p className="text-sm text-warning-emphasis">
                <strong>{t.starterNotice}.</strong> Os modelos iniciais são pontos de partida neutros, não pareceres
                jurídicos.
            </p>
            <Button
                variant="secondary"
                size="sm"
                className="mt-3"
                onClick={() => send('/erp/juridico/modelos/carregar-iniciais', {})}
            >
                {t.starterLoad}
            </Button>
        </section>
    );
}

function FieldReference({ fields }: { fields: Props['fields'] }) {
    return (
        <section aria-labelledby="fields-title" className="mb-8">
            <h2 id="fields-title" className="text-lg font-semibold text-foreground">
                {t.fieldsTitle}
            </h2>
            <p className="mt-1 text-sm text-foreground-muted">{t.fieldsHelp}</p>
            <ul className="mt-2 grid gap-1 text-sm text-foreground sm:grid-cols-2">
                {fields.map((field) => (
                    <li key={field.name}>
                        <code className="rounded bg-surface-subtle px-1">{`{{${field.name}}}`}</code> {field.label}
                        <span className="text-foreground-muted"> — {field.source}</span>
                    </li>
                ))}
            </ul>
        </section>
    );
}

function TemplateSection({
    templates,
    documentTypes,
    perms,
}: {
    templates: TemplateRow[];
    documentTypes: string[];
    perms: TemplatePerms;
}) {
    return (
        <section aria-labelledby="templates-title">
            <h2 id="templates-title" className="text-lg font-semibold text-foreground">
                {t.templatesTitle}
            </h2>
            <div className="mt-4 space-y-4">
                {templates.length === 0 && <p className="text-sm text-foreground-muted">{t.templatesEmpty}</p>}
                {templates.map((template) => (
                    <TemplateCard key={template.id} template={template} perms={perms} />
                ))}
            </div>
            {perms.canManage && <NewTemplateForm documentTypes={documentTypes} />}
        </section>
    );
}

export default function DocumentTemplates(props: Props) {
    const { firm, can_manage } = props;
    const perms = { canManage: can_manage, canGenerate: props.can_generate };
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <header className="mb-6">
                <h1 className="font-serif text-2xl text-foreground">{t.pageTitle}</h1>
                <p className="mt-1 text-sm text-foreground-muted">{t.pageDescription}</p>
            </header>
            <PageNotices />
            {can_manage && <StarterNotice />}
            <FieldReference fields={props.fields} />
            {can_manage && <ClauseSection clauses={props.clauses} categories={props.categories} />}
            <TemplateSection templates={props.templates} documentTypes={props.document_types} perms={perms} />
        </ErpLayout>
    );
}
