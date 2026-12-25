import { type FormEvent, useState } from 'react';

import { documentTemplatesPtBR as t } from '../../../../i18n/document-templates';
import { Badge, Button, buttonClasses, Card, FormField, Textarea, useConfirm } from '../../../ui';
import { send, type TemplateRow } from './shared';

export type TemplatePerms = {
    canManage: boolean;
    canGenerate: boolean;
    /** `?legal_case_id=` or `?contact_id=` of the record the document is for. */
    subject?: string;
};

function TemplateHeader({ template, live }: { template: TemplateRow; live: boolean }) {
    return (
        <header className="flex flex-wrap items-center gap-2">
            <h3 className="font-semibold text-foreground">{template.name}</h3>
            <Badge>{t.kindLabels[template.document_type] ?? template.document_type}</Badge>
            {template.starter && <Badge tone="warning">{t.starterBadge}</Badge>}
            {template.restricted && <span className="text-xs text-foreground">{t.templateRestricted}</span>}
            <span className={`text-xs font-semibold ${live ? 'text-success-emphasis' : 'text-foreground-muted'}`}>
                {live ? t.templateLive : t.templateNotPublished}
            </span>
        </header>
    );
}

function TemplateActions({ template, live, perms }: { template: TemplateRow; live: boolean; perms: TemplatePerms }) {
    const confirm = useConfirm();
    const unpublish = async () => {
        const question = {
            title: t.confirmUnpublish,
            description: t.confirmUnpublishDetail,
            confirmLabel: t.templateUnpublish,
            tone: 'danger' as const,
        };
        if (!(await confirm(question))) return;
        send(`/erp/juridico/modelos/${template.id}/despublicar`, { expected_revision: template.revision });
    };
    return (
        <div className="mt-3 flex flex-wrap gap-2">
            {perms.canGenerate && live && (
                <a
                    className={buttonClasses('primary', 'md')}
                    href={`/erp/juridico/modelos/${template.id}/gerar${perms.subject ?? ''}`}
                >
                    {t.templateGenerate}
                </a>
            )}
            {perms.canManage && live && (
                <Button variant="secondary" onClick={unpublish}>
                    {t.templateUnpublish}
                </Button>
            )}
        </div>
    );
}

function TemplateVersions({ template }: { template: TemplateRow }) {
    const publish = (versionId: number) =>
        send(`/erp/juridico/modelos/${template.id}/publicar`, {
            expected_revision: template.revision,
            version_id: versionId,
        });
    return (
        <>
            <h4 className="mt-4 text-sm font-semibold text-foreground">{t.templateVersionsTitle}</h4>
            <ul className="mt-2 space-y-2 text-sm text-foreground">
                {template.versions.map((version) => (
                    <li key={version.id} className="flex flex-wrap items-center gap-2">
                        <span>
                            v{version.version_number}{' '}
                            <span className="text-foreground-muted">
                                ({version.published ? t.publishedVersion : t.draftVersion})
                            </span>
                        </span>
                        {version.change_note && <span className="text-foreground-muted">{version.change_note}</span>}
                        {!version.published && (
                            <Button size="sm" variant="secondary" onClick={() => publish(version.id)}>
                                {t.templatePublish}
                            </Button>
                        )}
                    </li>
                ))}
            </ul>
        </>
    );
}

function SourceEditor({ template }: { template: TemplateRow }) {
    const [draft, setDraft] = useState<string | null>(null);
    const source = draft ?? template.source ?? '';
    const submit = (event: FormEvent) => {
        event.preventDefault();
        send(`/erp/juridico/modelos/${template.id}/versoes`, {
            expected_revision: template.revision,
            name: template.name,
            document_type: template.document_type,
            restricted: template.restricted,
            source,
            change_note: '',
        });
    };
    return (
        <form className="mt-3 space-y-2" onSubmit={submit}>
            <FormField id={`template-${template.id}-source`} label={t.source}>
                <Textarea
                    className="font-mono"
                    rows={8}
                    value={source}
                    onChange={(event) => setDraft(event.target.value)}
                />
            </FormField>
            <Button type="submit" size="sm" variant="secondary">
                {t.templateNewVersion}
            </Button>
        </form>
    );
}

export function TemplateCard({ template, perms }: { template: TemplateRow; perms: TemplatePerms }) {
    const live = template.published_version_id !== null;
    return (
        <Card as="article" className="p-4">
            <TemplateHeader template={template} live={live} />
            <TemplateActions template={template} live={live} perms={perms} />
            {perms.canManage && (
                <>
                    <TemplateVersions template={template} />
                    <SourceEditor template={template} />
                </>
            )}
        </Card>
    );
}
