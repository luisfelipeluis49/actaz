import { checklistKinds, checklistText as text, funnelText, practiceAreas } from '../../i18n/crm';
import { CrmField, crmButton, crmField } from './Fields';
import type { TemplateItem } from './contact/IntakeChecklists';
import {
    type ChecklistTemplateFormModel,
    type DraftItem,
    type Template,
    useChecklistTemplateForm,
} from './useChecklistTemplateForm';

const itemAction =
    'ax-focus-ring min-h-8 rounded-sm px-2 text-foreground underline underline-offset-2 disabled:opacity-55';

type Model = { model: ChecklistTemplateFormModel };

function HeaderFields({ model }: Model) {
    const { form, errors, field, prefix } = model;
    return (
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
    );
}

type ItemProps = Model & { item: DraftItem; index: number };

function ItemFields({ model, item, index }: ItemProps) {
    const { errors, field } = model;
    const id = `${model.prefix}-item-${item.key}`;
    const labelField = `items.${index}.label`;
    const kindField = `items.${index}.kind`;
    return (
        <div className="grid gap-3 sm:grid-cols-[2fr_1fr]">
            <CrmField id={`${id}-label`} label={text.itemLabel} error={errors[labelField]}>
                <input
                    {...field(labelField, `${id}-label`)}
                    className={crmField}
                    value={item.label}
                    onChange={(event) => model.changeItem(item.key, { label: event.target.value })}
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
                        model.changeItem(item.key, { kind: event.target.value as TemplateItem['kind'] })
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
    );
}

function ItemActions({ model, index, name }: Omit<ItemProps, 'item'> & { name: string }) {
    const count = model.form.data.items.length;
    const actions = [
        [text.moveUp, index === 0, () => model.moveItem(index, -1)],
        [text.moveDown, index === count - 1, () => model.moveItem(index, 1)],
        [text.removeItem, count === 1, () => model.removeItem(index)],
    ] as const;
    return (
        <div className="flex flex-wrap gap-2 text-sm">
            {actions.map(([label, disabled, onClick]) => (
                <button
                    key={label}
                    type="button"
                    className={itemAction}
                    disabled={disabled}
                    aria-label={`${label} · ${name}`}
                    onClick={onClick}
                >
                    {label}
                </button>
            ))}
        </div>
    );
}

function ItemFieldset({ model, item, index }: ItemProps) {
    const name = text.item(index + 1);
    const requiredError = model.errors[`items.${index}.required`];
    return (
        <li>
            <fieldset className="space-y-3 rounded-card border border-border bg-surface p-3">
                <legend className="px-1 text-sm font-medium text-foreground">{name}</legend>
                <ItemFields model={model} item={item} index={index} />
                <label className="flex w-fit items-center gap-2 text-sm text-foreground">
                    <input
                        type="checkbox"
                        className="ax-focus-ring size-4 accent-primary"
                        checked={item.required}
                        onChange={(event) => model.changeItem(item.key, { required: event.target.checked })}
                    />
                    {text.required}
                </label>
                {requiredError && (
                    <p role="alert" className="font-medium text-danger">
                        {requiredError}
                    </p>
                )}
                <ItemActions model={model} index={index} name={name} />
            </fieldset>
        </li>
    );
}

export function ChecklistTemplateForm({ template }: { template?: Template }) {
    const model = useChecklistTemplateForm(template);
    const { form, errors } = model;
    return (
        <form onSubmit={model.submit} aria-label={template?.name ?? text.newTemplate} className="space-y-4">
            <HeaderFields model={model} />
            {errors.items && (
                <p role="alert" className="font-medium text-danger">
                    {errors.items}
                </p>
            )}
            <ol className="space-y-3">
                {form.data.items.map((item, index) => (
                    <ItemFieldset key={item.key} model={model} item={item} index={index} />
                ))}
            </ol>
            <div className="flex flex-wrap items-center gap-3">
                <button
                    type="button"
                    className={`${itemAction} text-sm`}
                    disabled={form.data.items.length >= 30}
                    onClick={model.addItem}
                >
                    {text.addItem}
                </button>
                <button type="submit" className={crmButton} disabled={form.processing}>
                    {text.save}
                </button>
                <p role="status" className="text-sm text-foreground-muted">
                    {form.recentlySuccessful ? text.templateSaved : ''}
                </p>
            </div>
        </form>
    );
}
