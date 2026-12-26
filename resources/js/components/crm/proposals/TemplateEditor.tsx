import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useId, useState } from 'react';

import { practiceAreas } from '../../../i18n/crm';
import { templateText as text } from '../../../i18n/proposals';
import { unreadableText } from '../../../i18n/unreadable';
import { Swap } from '../../motion';
import { FormField, Input, Notice, Select, useConfirm } from '../../ui';
import { EditorFooter } from '../editor/EditorFooter';
import type { Editor } from '../editor/useEditor';
import { SplitDetail } from '../SplitView';
import { withoutBlanks } from './payload';
import { TermsFields } from './TermsFields';
import { templatePath, type Terms } from './types';

export type ProposalTemplate = {
    id: number;
    name: string;
    practice_area: string | null;
    terms: Terms;
    terms_unreadable: boolean;
};
export type TemplateEntry = ProposalTemplate & { title: string; note: string };

const areas = Object.entries(practiceAreas).map(([value, label]) => ({ value, label }));

type EditorProps = {
    /** None: a new one, which starts from `initial`. */
    template?: TemplateEntry;
    initial: Terms;
    editor: Editor<TemplateEntry>;
    /** The list a save brought, ready for the editor. */
    entriesOf: (page: { props: object }) => TemplateEntry[];
};

type Values = Pick<ProposalTemplate, 'name' | 'practice_area' | 'terms'>;
const valuesOf = ({ name, practice_area, terms }: Values): Values => ({ name, practice_area, terms });

/** The same form before and after the first save: what the server kept becomes what there is to compare with. */
function useTemplateForm({ template, initial, editor, entriesOf }: EditorProps) {
    const { unsaved, created } = editor;
    const form = useForm(valuesOf(template ?? { name: '', practice_area: null, terms: initial }));
    useEffect(() => {
        unsaved.current = form.isDirty;
        return () => void (unsaved.current = false);
    }, [unsaved, form.isDirty]);
    function save(event: FormEvent) {
        event.preventDefault();
        const sent = form.data;
        const onSuccess = (page: { props: object }) => {
            const rows = entriesOf(page);
            const kept = template ? rows.find(({ id }) => id === template.id) : created(rows);
            if (!kept) return;
            form.setDefaults(valuesOf(kept));
            form.setData((now) => (now === sent ? valuesOf(kept) : now));
        };
        const here = { preserveScroll: true, preserveState: true, onSuccess } as const;
        form.transform((data) => ({ ...data, terms: withoutBlanks(data.terms) }));
        if (template) form.patch(`${templatePath}/${template.id}`, here);
        else form.post(templatePath, here);
    }
    return { form, save };
}

function useRemoval(template?: TemplateEntry) {
    const confirm = useConfirm();
    const [busy, setBusy] = useState(false);
    if (!template) return undefined;
    const { id, name } = template;
    const question = { title: text.removeTitle(name), description: text.removeNote, confirmLabel: text.remove };
    async function onClick() {
        if (!(await confirm({ ...question, tone: 'danger' }))) return;
        router.delete(`${templatePath}/${id}`, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
        });
    }
    return { label: text.remove, onClick, busy };
}

type TemplateForm = ReturnType<typeof useTemplateForm>['form'];

function IdentityFields({ form }: { form: TemplateForm }) {
    const { data, errors, setData } = form;
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField label={text.name} error={errors.name} required>
                <Input
                    maxLength={100}
                    autoComplete="off"
                    value={data.name}
                    onChange={({ target }) => setData('name', target.value)}
                />
            </FormField>
            <FormField label={text.area} error={errors.practice_area}>
                <Select
                    value={data.practice_area ?? ''}
                    placeholder={text.allAreas}
                    options={areas}
                    onChange={({ target }) => setData('practice_area', target.value || null)}
                />
            </FormField>
        </div>
    );
}

/** What does not belong to the name or the area: the server speaks of the terms as a whole. */
function problemsOf(errors: Record<string, string | undefined>) {
    const { name: _name, practice_area: _area, ...others } = errors;
    return Object.values(others).filter(Boolean).join(' ');
}

type TemplateFormProps = { id: string; form: TemplateForm; lost?: boolean; onSubmit: (event: FormEvent) => void };

/** Its name and area, then the same terms a proposal has. */
function TemplateFields({ id, form, lost, onSubmit }: TemplateFormProps) {
    const problems = problemsOf(form.errors);
    return (
        <form id={id} onSubmit={onSubmit} className="space-y-8">
            {problems && (
                <Notice tone="danger" role="alert">
                    {problems}
                </Notice>
            )}
            {lost && (
                <Notice tone="warning" role="status">
                    {unreadableText.templateTerms}
                </Notice>
            )}
            <IdentityFields form={form} />
            <TermsFields
                strict
                variant="plain"
                terms={form.data.terms}
                area={form.data.practice_area}
                onChange={(terms) => form.setData('terms', terms)}
            />
        </form>
    );
}

/** One template, open beside the list. */
export function TemplateEditor(props: EditorProps) {
    const { template } = props;
    const formId = useId();
    const { form, save } = useTemplateForm(props);
    const remove = useRemoval(template);
    const title = template?.name ?? text.unnamed;
    return (
        <SplitDetail
            id={0}
            label={text.editing(title)}
            settled={props.editor.settled}
            header={
                <h2 className="text-[1.0625rem] leading-snug font-semibold [overflow-wrap:anywhere]">
                    <Swap value={title}>{title}</Swap>
                </h2>
            }
            footer={
                <EditorFooter
                    formId={formId}
                    submit={template ? text.save : text.create}
                    unsaved={form.isDirty}
                    saving={form.processing}
                    remove={remove}
                />
            }
        >
            <TemplateFields id={formId} form={form} lost={template?.terms_unreadable} onSubmit={save} />
        </SplitDetail>
    );
}
