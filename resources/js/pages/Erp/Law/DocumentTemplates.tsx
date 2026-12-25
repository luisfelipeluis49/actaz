import { Head, usePage } from '@inertiajs/react';

import { Lively } from '../../../components/motion';
import { Notice } from '../../../components/law/tools/Notice';
import { ClauseSection } from '../../../components/law/tools/templates/ClauseSection';
import { NewTemplateForm } from '../../../components/law/tools/templates/NewTemplateForm';
import { type ClauseRow, send, subjectOf, type TemplateRow } from '../../../components/law/tools/templates/shared';
import { TemplateCard, type TemplatePerms } from '../../../components/law/tools/templates/TemplateCard';
import { Button, EmptyState, Section } from '../../../components/ui';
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
                <Notice tone="success" role="status">
                    {status}
                </Notice>
            )}
            {pageErrors &&
                Object.values(pageErrors).map((message) => (
                    <Notice key={message} tone="danger" role="alert">
                        {message}
                    </Notice>
                ))}
        </>
    );
}

function StarterNotice() {
    const load = () => send('/erp/juridico/modelos/carregar-iniciais', {});
    return (
        <Notice
            tone="warning"
            action={
                <Button variant="secondary" size="sm" onClick={load}>
                    {t.starterLoad}
                </Button>
            }
        >
            <strong>{t.starterNotice}.</strong> Os modelos iniciais são pontos de partida neutros, não pareceres
            jurídicos.
        </Notice>
    );
}

function FieldReference({ fields }: { fields: Props['fields'] }) {
    return (
        <Section title={t.fieldsTitle} description={t.fieldsHelp}>
            <ul className="grid gap-1 text-sm text-foreground sm:grid-cols-2">
                {fields.map((field) => (
                    <li key={field.name}>
                        <code className="rounded bg-surface-subtle px-1">{`{{${field.name}}}`}</code> {field.label}
                        <span className="text-foreground-muted"> — {field.source}</span>
                    </li>
                ))}
            </ul>
        </Section>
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
        <Section variant="plain" title={t.templatesTitle}>
            {templates.length === 0 ? (
                <EmptyState title={t.templatesEmpty}>{t.templatesEmptyHint}</EmptyState>
            ) : (
                <Lively as="div" className="space-y-4">
                    {templates.map((template) => (
                        <TemplateCard key={template.id} template={template} perms={perms} />
                    ))}
                </Lively>
            )}
            {perms.canManage && <NewTemplateForm documentTypes={documentTypes} />}
        </Section>
    );
}

/** Choosing a template for a case or a client: only what can be filled in, without the tools that edit templates. */
function ChooseTemplate({ templates, subject }: { templates: TemplateRow[]; subject: string }) {
    const ready = templates.filter((template) => template.published_version_id !== null);
    return (
        <>
            <Notice>{t.choose.hint}</Notice>
            {ready.length === 0 ? (
                <EmptyState title={t.choose.none}>{t.choose.noneHint}</EmptyState>
            ) : (
                <div className="space-y-4">
                    {ready.map((template) => (
                        <TemplateCard
                            key={template.id}
                            template={template}
                            perms={{ canManage: false, canGenerate: true, subject }}
                        />
                    ))}
                </div>
            )}
        </>
    );
}

export default function DocumentTemplates(props: Props) {
    const { firm, can_manage } = props;
    const subject = subjectOf(usePage().url);
    if (subject !== '' && props.can_generate) {
        return (
            <ErpLayout firmName={firm.name} title={t.choose.title} description={t.choose.description}>
                <Head title={`${t.choose.title} — ActaZ`} />
                <div className="space-y-6">
                    <PageNotices />
                    <ChooseTemplate templates={props.templates} subject={subject} />
                </div>
            </ErpLayout>
        );
    }
    const perms = { canManage: can_manage, canGenerate: props.can_generate };
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle} description={t.pageDescription}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <div className="space-y-6">
                <PageNotices />
                {can_manage && <StarterNotice />}
                <FieldReference fields={props.fields} />
                {can_manage && <ClauseSection clauses={props.clauses} categories={props.categories} />}
                <TemplateSection templates={props.templates} documentTypes={props.document_types} perms={perms} />
            </div>
        </ErpLayout>
    );
}
