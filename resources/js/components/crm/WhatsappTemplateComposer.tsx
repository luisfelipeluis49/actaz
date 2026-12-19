import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { whatsappText } from '../../i18n/whatsapp';
import { Button, FormField, Input, Select } from '../ui';
import { FormErrors, type ThreadItem, type WhatsappTemplate } from './whatsapp-types';

const text = whatsappText.templates;

export type PreviewSegment = { key: string; text: string; param: boolean; filled: boolean };

/** Splits a `{{n}}` body into text and parameter segments (rendered as React text, never HTML). */
export function templatePreviewSegments(template: WhatsappTemplate, values: string[]): PreviewSegment[] {
    return template.body_preview.split(/\{\{(\d+)\}\}/).map((part, index) => {
        if (index % 2 === 0) return { key: `t${index}`, text: part, param: false, filled: false };
        const position = Number(part) - 1;
        const value = values[position]?.trim() ?? '';
        const label = template.params[position]?.label ?? part;
        return { key: `p${index}`, text: value || `[${label}]`, param: true, filled: value !== '' };
    });
}

// Mirrors services/whatsapp/templates.rs: service-layer 422s render the generic Error page,
// so the same rules are checked here to keep the message inline.
// eslint-disable-next-line no-control-regex
const CONTROL_CHARS = /[\u0000-\u001f\u007f]/;

/** pt-BR error per parameter index, or an empty object when every parameter is valid. */
export function validateTemplateParams(template: WhatsappTemplate, values: string[]): Record<string, string> {
    const errors: Record<string, string> = {};
    template.params.forEach((param, index) => {
        const value = values[index]?.trim() ?? '';
        if (!value) errors[`params.${index}`] = `Preencha o parâmetro "${param.label}".`;
        else if (CONTROL_CHARS.test(value)) errors[`params.${index}`] = text.paramControlChars;
    });
    return errors;
}

function TemplatePreview({ template, values }: { template: WhatsappTemplate; values: string[] }) {
    return (
        <figure className="space-y-1.5">
            <figcaption className="text-sm font-medium text-foreground">{text.previewLabel}</figcaption>
            <p
                data-template-preview
                aria-live="polite"
                className="rounded-card border border-border bg-surface-subtle p-3 text-sm whitespace-pre-wrap text-foreground"
            >
                {templatePreviewSegments(template, values).map((segment) =>
                    segment.param ? (
                        <span
                            key={segment.key}
                            data-param={segment.filled ? 'filled' : 'empty'}
                            className={
                                segment.filled
                                    ? 'rounded-control bg-info-subtle px-1 font-medium text-info-emphasis'
                                    : 'rounded-control bg-neutral-subtle px-1 text-neutral-emphasis italic'
                            }
                        >
                            {segment.text}
                        </span>
                    ) : (
                        <span key={segment.key}>{segment.text}</span>
                    ),
                )}
            </p>
        </figure>
    );
}

function useTemplateForm(thread: ThreadItem, templates: WhatsappTemplate[]) {
    const form = useForm({ template_name: '', language_code: 'pt_BR', params: [] as string[] });
    const template = templates.find((t) => t.name === form.data.template_name) ?? null;
    function selectTemplate(name: string) {
        const next = templates.find((t) => t.name === name);
        form.clearErrors();
        form.setData({ template_name: name, language_code: 'pt_BR', params: next ? next.params.map(() => '') : [] });
    }
    function setParam(index: number, value: string) {
        form.setData(
            'params',
            form.data.params.map((v, i) => (i === index ? value : v)),
        );
    }
    function submit(e: FormEvent) {
        e.preventDefault();
        if (!template) return form.setError('template_name', text.selectRequired);
        const invalid = validateTemplateParams(template, form.data.params);
        form.clearErrors();
        if (Object.keys(invalid).length > 0) return form.setError(invalid as typeof form.errors);
        form.post(`/erp/crm/whatsapp/${thread.id}/template`, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
        });
    }
    return { form, template, selectTemplate, setParam, submit };
}

function TemplateForm({ thread, templates }: { thread: ThreadItem; templates: WhatsappTemplate[] }) {
    const { form, template, selectTemplate, setParam, submit } = useTemplateForm(thread, templates);
    const options = templates.map((t) => ({ value: t.name, label: t.label }));
    return (
        <form onSubmit={submit} className="space-y-4" aria-busy={form.processing || undefined}>
            <FormField label={text.selectLabel} hint={template?.description} error={form.errors.template_name} required>
                <Select
                    options={options}
                    placeholder={text.selectPlaceholder}
                    value={form.data.template_name}
                    onChange={(e) => selectTemplate(e.target.value)}
                />
            </FormField>
            {template?.params.map((param, index) => (
                <FormField
                    key={`${template.name}-${param.key}`}
                    label={param.label}
                    error={(form.errors as Record<string, string | undefined>)[`params.${index}`]}
                    required
                >
                    <Input
                        name={`params.${index}`}
                        value={form.data.params[index] ?? ''}
                        placeholder={param.placeholder}
                        maxLength={param.max_length}
                        onChange={(e) => setParam(index, e.target.value)}
                    />
                </FormField>
            ))}
            {template && <TemplatePreview template={template} values={form.data.params} />}
            <FormErrors
                errors={form.errors}
                shown={['template_name', ...(template?.params.map((_, index) => `params.${index}`) ?? [])]}
            />
            <Button type="submit" disabled={!template} loading={form.processing} loadingLabel={text.sending}>
                {text.send}
            </Button>
        </form>
    );
}

function disabledReason(thread: ThreadItem): string | null {
    if (thread.opted_out) return text.disabledOptOut;
    if (!thread.opted_in) return text.disabledNoOptIn;
    return null;
}

/** Collapsible composer for reviewed pt_BR Utility templates; open by default outside the 24h window. */
export function TemplateComposer({ thread, templates }: { thread: ThreadItem; templates: WhatsappTemplate[] }) {
    const reason = disabledReason(thread);
    return (
        <details
            data-template-composer
            open={!thread.window_open}
            className="rounded-card border border-border bg-surface"
        >
            <summary className="ax-focus-ring cursor-pointer rounded-card px-4 py-3 text-sm font-medium text-foreground">
                {text.heading}
            </summary>
            <div className="space-y-3 border-t border-border px-4 py-4">
                <p className="text-sm text-foreground-muted">{text.description}</p>
                {reason ? (
                    <p
                        data-template-disabled
                        role="note"
                        className="rounded-control bg-warning-subtle px-3 py-2 text-sm font-medium text-warning-emphasis"
                    >
                        {reason}
                    </p>
                ) : templates.length === 0 ? (
                    <p className="text-sm text-foreground-muted">{text.empty}</p>
                ) : (
                    <TemplateForm thread={thread} templates={templates} />
                )}
            </div>
        </details>
    );
}
