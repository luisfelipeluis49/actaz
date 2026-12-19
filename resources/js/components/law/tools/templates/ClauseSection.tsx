import { type FormEvent, useState } from 'react';

import { documentTemplatesPtBR as t } from '../../../../i18n/document-templates';
import { Badge, Button, Card, FormField, Input, Select, Textarea } from '../../../ui';
import { type ClauseRow, newItemFormClass, send } from './shared';

function ClauseHeader({ clause }: { clause: ClauseRow }) {
    return (
        <header className="flex flex-wrap items-center gap-2">
            <h3 className="font-semibold text-foreground">{clause.title}</h3>
            <Badge>{t.categoryLabels[clause.category] ?? clause.category}</Badge>
            {clause.version_number !== null && (
                <span className="text-xs text-foreground-muted">{t.clauseVersion(clause.version_number)}</span>
            )}
            {clause.starter && <Badge tone="warning">{t.starterBadge}</Badge>}
            {!clause.active && <span className="text-xs font-semibold text-danger">{t.clauseInactive}</span>}
            <span className="text-xs text-foreground-muted">ID {clause.id}</span>
        </header>
    );
}

function ClauseCard({ clause }: { clause: ClauseRow }) {
    const [draft, setDraft] = useState<string | null>(null);
    const body = draft ?? clause.body ?? '';
    const submit = (event: FormEvent) => {
        event.preventDefault();
        send(`/erp/juridico/modelos/clausulas/${clause.id}/versoes`, {
            expected_revision: clause.revision,
            category: clause.category,
            title: clause.title,
            tags: clause.tags,
            applies_to: clause.applies_to ?? '',
            body,
            change_note: '',
        });
    };
    const toggle = () =>
        send(`/erp/juridico/modelos/clausulas/${clause.id}/ativo`, {
            expected_revision: clause.revision,
            active: !clause.active,
        });
    return (
        <Card as="article" className="p-4">
            <ClauseHeader clause={clause} />
            <p className="mt-2 text-sm whitespace-pre-wrap text-foreground">{clause.body}</p>
            <div className="mt-3 flex flex-wrap gap-2">
                <Button size="sm" variant="secondary" onClick={toggle}>
                    {clause.active ? t.clauseDeactivate : t.clauseActivate}
                </Button>
            </div>
            <form className="mt-3 space-y-2" onSubmit={submit}>
                <FormField id={`clause-${clause.id}-body`} label={t.body}>
                    <Textarea rows={3} value={body} onChange={(event) => setDraft(event.target.value)} />
                </FormField>
                <Button type="submit" size="sm" variant="secondary">
                    {t.clauseNewVersion}
                </Button>
            </form>
        </Card>
    );
}

const EMPTY_CLAUSE = { title: '', body: '', tags: '', applies_to: '', change_note: '' };

function NewClauseForm({ categories }: { categories: string[] }) {
    const [clause, setClause] = useState({ category: categories[0] ?? 'outros', ...EMPTY_CLAUSE });
    const set = (key: keyof typeof clause) => (e: { target: { value: string } }) =>
        setClause({ ...clause, [key]: e.target.value });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        send('/erp/juridico/modelos/clausulas', clause);
        setClause({ ...clause, ...EMPTY_CLAUSE });
    };
    return (
        <form onSubmit={submit} className={newItemFormClass}>
            <h3 className="font-semibold text-foreground">{t.clauseNew}</h3>
            <div className="grid gap-3 sm:grid-cols-2">
                <FormField id="new-clause-category" label={t.category}>
                    <Select
                        value={clause.category}
                        onChange={set('category')}
                        options={categories.map((c) => ({ value: c, label: t.categoryLabels[c] ?? c }))}
                    />
                </FormField>
                <FormField id="new-clause-title" label={t.clauseTitle}>
                    <Input value={clause.title} onChange={set('title')} required />
                </FormField>
                <FormField id="new-clause-tags" label={t.tags}>
                    <Input value={clause.tags} onChange={set('tags')} />
                </FormField>
                <FormField id="new-clause-applies" label={t.appliesTo}>
                    <Input value={clause.applies_to} onChange={set('applies_to')} />
                </FormField>
            </div>
            <FormField id="new-clause-body" label={t.body}>
                <Textarea rows={4} value={clause.body} onChange={set('body')} required />
            </FormField>
            <Button type="submit">{t.save}</Button>
        </form>
    );
}

export function ClauseSection({ clauses, categories }: { clauses: ClauseRow[]; categories: string[] }) {
    return (
        <section aria-labelledby="clauses-title" className="mb-10">
            <h2 id="clauses-title" className="text-lg font-semibold text-foreground">
                {t.clausesTitle}
            </h2>
            <div className="mt-4 space-y-4">
                {clauses.length === 0 && <p className="text-sm text-foreground-muted">{t.clausesEmpty}</p>}
                {clauses.map((clause) => (
                    <ClauseCard key={clause.id} clause={clause} />
                ))}
            </div>
            <NewClauseForm categories={categories} />
        </section>
    );
}
