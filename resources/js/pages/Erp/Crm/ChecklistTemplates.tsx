import { Head, useForm } from '@inertiajs/react';
import { type FormEvent, useRef } from 'react';
import { CrmField, crmButton, crmField } from '../../../components/crm/Fields';
import { usePendingFocus } from '../../../components/crm/focus';
import type { ChecklistTemplateOption, TemplateItem } from '../../../components/crm/IntakeChecklists';
import { checklistKinds, checklistText as text, funnelText, practiceAreas } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

type Template = ChecklistTemplateOption & { items: TemplateItem[] };
type DraftItem = TemplateItem & { key: number };
const blankItem: TemplateItem = { label: '', required: true, kind: 'documento' };
const templatesPath = '/erp/crm/checklist-templates';
const itemAction = 'min-h-8 rounded-sm px-2 underline underline-offset-2 disabled:opacity-60';

function TemplateForm({ template }: { template?: Template }) {
    const prefix = template ? `template-${template.id}` : 'new-template';
    const nextKey = useRef(template?.items.length ?? 1);
    const focusAfterRender = usePendingFocus();
    const form = useForm({
        name: template?.name ?? '',
        practice_area: template?.practice_area ?? '',
        items: (template?.items ?? [blankItem]).map((item, key) => ({ ...item, key })),
    });
    const errors: Record<string, string> = form.errors;

    function field(name: string, id = `${prefix}-${name}`) {
        return {
            id,
            'aria-invalid': Boolean(errors[name]),
            'aria-describedby': errors[name] ? `${id}-error` : undefined,
        };
    }

    function changeItem(key: number, changes: Partial<TemplateItem>) {
        form.setData(
            'items',
            form.data.items.map((item) => (item.key === key ? { ...item, ...changes } : item)),
        );
    }

    function setItems(items: DraftItem[], focusKey: number) {
        form.clearErrors();
        form.setData('items', items);
        focusAfterRender([`${prefix}-item-${focusKey}-label`]);
    }

    function moveItem(index: number, direction: -1 | 1) {
        const items = [...form.data.items];
        const [item] = items.splice(index, 1);
        items.splice(index + direction, 0, item);
        setItems(items, item.key);
    }

    function removeItem(index: number) {
        const items = form.data.items.filter((_, position) => position !== index);
        setItems(items, items[Math.min(index, items.length - 1)].key);
    }

    function addItem() {
        const key = nextKey.current++;
        setItems([...form.data.items, { ...blankItem, key }], key);
    }

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.transform((data) => ({
            name: data.name,
            practice_area: data.practice_area || null,
            items: data.items.map(({ label, kind, required }) => ({ label, kind, required })),
        }));
        if (template) {
            form.patch(`${templatesPath}/${template.id}`, { preserveScroll: true });
        } else {
            form.post(templatesPath, {
                preserveScroll: true,
                onSuccess: () => form.reset(),
            });
        }
    }

    return (
        <form onSubmit={submit} aria-label={template?.name ?? text.newTemplate} className="space-y-4">
            <div className="grid gap-4 sm:grid-cols-2">
                <CrmField id={`${prefix}-name`} label={text.templateName} error={errors.name}>
                    <input
                        {...field('name')}
                        className={crmField}
                        value={form.data.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                        required
                        maxLength={80}
                    />
                </CrmField>
                <CrmField id={`${prefix}-practice_area`} label={funnelText.practiceArea} error={errors.practice_area}>
                    <select
                        {...field('practice_area')}
                        className={crmField}
                        value={form.data.practice_area}
                        onChange={(event) =>
                            form.setData('practice_area', event.target.value as typeof form.data.practice_area)
                        }
                    >
                        <option value="">{text.anyArea}</option>
                        {Object.entries(practiceAreas).map(([value, label]) => (
                            <option key={value} value={value}>
                                {label}
                            </option>
                        ))}
                    </select>
                </CrmField>
            </div>
            {errors.items && (
                <p role="alert" className="text-red-700">
                    {errors.items}
                </p>
            )}
            <ol className="space-y-3">
                {form.data.items.map((item, index) => {
                    const id = `${prefix}-item-${item.key}`;
                    const labelField = `items.${index}.label`;
                    const kindField = `items.${index}.kind`;
                    const name = text.item(index + 1);
                    return (
                        <li key={item.key}>
                            <fieldset className="space-y-3 rounded-lg border border-slate-300 p-3">
                                <legend className="px-1 text-sm font-medium">{name}</legend>
                                <div className="grid gap-3 sm:grid-cols-[2fr_1fr]">
                                    <CrmField id={`${id}-label`} label={text.itemLabel} error={errors[labelField]}>
                                        <input
                                            {...field(labelField, `${id}-label`)}
                                            className={crmField}
                                            value={item.label}
                                            onChange={(event) => changeItem(item.key, { label: event.target.value })}
                                            required
                                            maxLength={120}
                                        />
                                    </CrmField>
                                    <CrmField id={`${id}-kind`} label={text.kind} error={errors[kindField]}>
                                        <select
                                            {...field(kindField, `${id}-kind`)}
                                            className={crmField}
                                            value={item.kind}
                                            onChange={(event) =>
                                                changeItem(item.key, {
                                                    kind: event.target.value as TemplateItem['kind'],
                                                })
                                            }
                                        >
                                            {Object.entries(checklistKinds).map(([value, label]) => (
                                                <option key={value} value={value}>
                                                    {label}
                                                </option>
                                            ))}
                                        </select>
                                    </CrmField>
                                </div>
                                <label className="flex w-fit items-center gap-2 text-sm">
                                    <input
                                        type="checkbox"
                                        checked={item.required}
                                        onChange={(event) => changeItem(item.key, { required: event.target.checked })}
                                    />
                                    {text.required}
                                </label>
                                {errors[`items.${index}.required`] && (
                                    <p role="alert" className="text-red-700">
                                        {errors[`items.${index}.required`]}
                                    </p>
                                )}
                                <div className="flex flex-wrap gap-2 text-sm">
                                    <button
                                        type="button"
                                        className={itemAction}
                                        disabled={index === 0}
                                        aria-label={`${text.moveUp} · ${name}`}
                                        onClick={() => moveItem(index, -1)}
                                    >
                                        {text.moveUp}
                                    </button>
                                    <button
                                        type="button"
                                        className={itemAction}
                                        disabled={index === form.data.items.length - 1}
                                        aria-label={`${text.moveDown} · ${name}`}
                                        onClick={() => moveItem(index, 1)}
                                    >
                                        {text.moveDown}
                                    </button>
                                    <button
                                        type="button"
                                        className={itemAction}
                                        disabled={form.data.items.length === 1}
                                        aria-label={`${text.removeItem} · ${name}`}
                                        onClick={() => removeItem(index)}
                                    >
                                        {text.removeItem}
                                    </button>
                                </div>
                            </fieldset>
                        </li>
                    );
                })}
            </ol>
            <div className="flex flex-wrap items-center gap-3">
                <button
                    type="button"
                    className={`${itemAction} text-sm`}
                    disabled={form.data.items.length >= 30}
                    onClick={addItem}
                >
                    {text.addItem}
                </button>
                <button type="submit" className={crmButton} disabled={form.processing}>
                    {text.save}
                </button>
                <p role="status" className="text-sm">
                    {form.recentlySuccessful ? text.templateSaved : ''}
                </p>
            </div>
        </form>
    );
}

export default function ChecklistTemplates({ firm, templates }: { firm: { name: string }; templates: Template[] }) {
    return (
        <ErpLayout firmName={firm.name} title={text.templates}>
            <Head title={text.templates} />
            <div className="mx-auto max-w-4xl space-y-4">
                <p className="text-sm text-slate-700">{text.templateHelp}</p>
                {templates.map((template) => (
                    <details key={template.id} className="rounded-lg border border-slate-200 bg-white p-4">
                        <summary className="cursor-pointer font-medium">
                            {template.name} ·{' '}
                            {template.practice_area ? practiceAreas[template.practice_area] : text.anyArea}
                        </summary>
                        <div className="mt-4">
                            <TemplateForm template={template} />
                        </div>
                    </details>
                ))}
                <section
                    aria-labelledby="new-checklist-template"
                    className="space-y-4 rounded-lg border border-slate-200 bg-white p-4"
                >
                    <h2 id="new-checklist-template" className="font-semibold">
                        {text.newTemplate}
                    </h2>
                    <TemplateForm />
                </section>
            </div>
        </ErpLayout>
    );
}
