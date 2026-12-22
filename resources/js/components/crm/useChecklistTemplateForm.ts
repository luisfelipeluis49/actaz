import { useForm } from '@inertiajs/react';
import { type FormEvent, useRef } from 'react';
import type { ChecklistTemplateOption, TemplateItem } from './contact/IntakeChecklists';
import { usePendingFocus } from './focus';

export type Template = ChecklistTemplateOption & { items: TemplateItem[] };
export type DraftItem = TemplateItem & { key: number };

const blankItem: TemplateItem = { label: '', required: true, kind: 'documento' };
const templatesPath = '/erp/crm/checklist-templates';

function useTemplateData(template?: Template) {
    return useForm({
        name: template?.name ?? '',
        practice_area: template?.practice_area ?? '',
        items: (template?.items ?? [blankItem]).map((item, key) => ({ ...item, key })),
    });
}

export type TemplateFormData = ReturnType<typeof useTemplateData>;

function itemEditing(form: TemplateFormData, prefix: string, focusAfterRender: (ids: string[]) => void) {
    const setItems = (items: DraftItem[], focusKey: number) => {
        form.clearErrors();
        form.setData('items', items);
        focusAfterRender([`${prefix}-item-${focusKey}-label`]);
    };
    return {
        changeItem: (key: number, changes: Partial<TemplateItem>) =>
            form.setData(
                'items',
                form.data.items.map((item) => (item.key === key ? { ...item, ...changes } : item)),
            ),
        moveItem: (index: number, direction: -1 | 1) => {
            const items = [...form.data.items];
            const [item] = items.splice(index, 1);
            items.splice(index + direction, 0, item);
            setItems(items, item.key);
        },
        removeItem: (index: number) => {
            const items = form.data.items.filter((_, position) => position !== index);
            setItems(items, items[Math.min(index, items.length - 1)].key);
        },
        setItems,
    };
}

function submitTemplate(form: TemplateFormData, template: Template | undefined, event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    form.transform((data) => ({
        name: data.name,
        practice_area: data.practice_area || null,
        items: data.items.map(({ label, kind, required }) => ({ label, kind, required })),
    }));
    if (template) {
        form.patch(`${templatesPath}/${template.id}`, { preserveScroll: true });
    } else {
        form.post(templatesPath, { preserveScroll: true, onSuccess: () => form.reset() });
    }
}

/** Template name, area and ordered items, with focus kept on the item a reorder/removal touched. */
export function useChecklistTemplateForm(template?: Template) {
    const prefix = template ? `template-${template.id}` : 'new-template';
    const nextKey = useRef(template?.items.length ?? 1);
    const focusAfterRender = usePendingFocus();
    const form = useTemplateData(template);
    const errors: Record<string, string> = form.errors;
    const editing = itemEditing(form, prefix, focusAfterRender);

    function field(name: string, id = `${prefix}-${name}`) {
        return {
            id,
            'aria-invalid': Boolean(errors[name]),
            'aria-describedby': errors[name] ? `${id}-error` : undefined,
        };
    }

    function addItem() {
        const key = nextKey.current++;
        editing.setItems([...form.data.items, { ...blankItem, key }], key);
    }

    const submit = (event: FormEvent<HTMLFormElement>) => submitTemplate(form, template, event);
    return { prefix, form, errors, field, addItem, submit, ...editing };
}

export type ChecklistTemplateFormModel = ReturnType<typeof useChecklistTemplateForm>;
