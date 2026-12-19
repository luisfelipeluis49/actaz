import { type FormEvent, useState } from 'react';

import { documentTemplatesPtBR as t } from '../../../../i18n/document-templates';
import { Button, FormField, Input, Select, Textarea } from '../../../ui';
import { newItemFormClass, send } from './shared';

function useNewTemplate(documentTypes: string[]) {
    const [template, setTemplate] = useState({
        name: '',
        document_type: documentTypes[0] ?? 'other',
        restricted: false,
        source: '',
        change_note: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        send('/erp/juridico/modelos', template);
        setTemplate({ ...template, name: '', source: '', change_note: '' });
    };
    return { template, setTemplate, submit };
}

function RestrictedToggle({ checked, onChange }: { checked: boolean; onChange: (value: boolean) => void }) {
    return (
        <label className="flex items-center gap-2 text-sm text-foreground">
            <input
                type="checkbox"
                checked={checked}
                onChange={(e) => onChange(e.target.checked)}
                className="ax-focus-ring size-4 accent-primary"
            />
            {t.restrictedLabel}
        </label>
    );
}

export function NewTemplateForm({ documentTypes }: { documentTypes: string[] }) {
    const { template, setTemplate, submit } = useNewTemplate(documentTypes);
    return (
        <form onSubmit={submit} className={newItemFormClass}>
            <h3 className="font-semibold text-foreground">{t.templateNew}</h3>
            <div className="grid gap-3 sm:grid-cols-2">
                <FormField id="new-template-name" label={t.name}>
                    <Input
                        value={template.name}
                        onChange={(e) => setTemplate({ ...template, name: e.target.value })}
                        required
                    />
                </FormField>
                <FormField id="new-template-type" label={t.documentType}>
                    <Select
                        value={template.document_type}
                        onChange={(e) => setTemplate({ ...template, document_type: e.target.value })}
                        options={documentTypes.map((kind) => ({ value: kind, label: t.kindLabels[kind] ?? kind }))}
                    />
                </FormField>
            </div>
            <RestrictedToggle
                checked={template.restricted}
                onChange={(restricted) => setTemplate({ ...template, restricted })}
            />
            <FormField id="new-template-source" label={t.source}>
                <Textarea
                    className="font-mono"
                    rows={8}
                    value={template.source}
                    onChange={(e) => setTemplate({ ...template, source: e.target.value })}
                    required
                />
            </FormField>
            <Button type="submit">{t.save}</Button>
        </form>
    );
}
