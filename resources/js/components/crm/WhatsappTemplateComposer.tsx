import { useForm } from '@inertiajs/react';
import { type FormEvent, useId, useState } from 'react';

import { chatText } from '../../i18n/crm-inbox';
import { whatsappText } from '../../i18n/whatsapp';
import { Button, Dialog, FormField, Input, Select } from '../ui';
import { CrmIcon } from './icons';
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

// Client-side convenience mirror of services/whatsapp/templates.rs for immediate inline feedback.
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
                className="rounded-card border border-border bg-surface-subtle p-3 text-sm leading-relaxed whitespace-pre-wrap text-foreground"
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

function useTemplateForm(thread: ThreadItem, templates: WhatsappTemplate[], onSent: () => void) {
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
        const onSuccess = () => {
            form.reset();
            onSent();
        };
        form.post(`/erp/crm/whatsapp/${thread.id}/template`, { preserveScroll: true, preserveState: true, onSuccess });
    }
    return { form, template, selectTemplate, setParam, submit };
}

type TemplateFormState = ReturnType<typeof useTemplateForm>;

function ParamFields({ state, template }: { state: TemplateFormState; template: WhatsappTemplate }) {
    const { form, setParam } = state;
    const errors = form.errors as Record<string, string | undefined>;
    return template.params.map((param, index) => (
        <FormField key={`${template.name}-${param.key}`} label={param.label} error={errors[`params.${index}`]} required>
            <Input
                name={`params.${index}`}
                value={form.data.params[index] ?? ''}
                placeholder={param.placeholder}
                maxLength={param.max_length}
                onChange={(e) => setParam(index, e.target.value)}
            />
        </FormField>
    ));
}

function TemplateForm({
    id,
    state,
    templates,
}: {
    id: string;
    state: TemplateFormState;
    templates: WhatsappTemplate[];
}) {
    const { form, template, selectTemplate, submit } = state;
    const options = templates.map((t) => ({ value: t.name, label: t.label }));
    const shown = ['template_name', ...(template?.params.map((_, index) => `params.${index}`) ?? [])];
    return (
        <form id={id} onSubmit={submit} noValidate className="space-y-4" aria-busy={form.processing || undefined}>
            <FormField label={text.selectLabel} hint={template?.description} error={form.errors.template_name} required>
                <Select
                    options={options}
                    placeholder={text.selectPlaceholder}
                    value={form.data.template_name}
                    onChange={(e) => selectTemplate(e.target.value)}
                />
            </FormField>
            {template && <ParamFields state={state} template={template} />}
            {template && <TemplatePreview template={template} values={form.data.params} />}
            <FormErrors errors={form.errors} shown={shown} />
        </form>
    );
}

/** Why no template may be sent to this person, or nothing when it may. */
export function templateRefusal(thread: ThreadItem): string | null {
    if (thread.opted_out) return text.disabledOptOut;
    if (!thread.opted_in) return text.disabledNoOptIn;
    return null;
}

type ComposerProps = {
    thread: ThreadItem;
    templates: WhatsappTemplate[];
    /** Beside a free answer it is the second choice; outside the 24 hours it is the only one. */
    quiet: boolean;
};

function ComposerButtons({ id, state, onClose }: { id: string; state: TemplateFormState; onClose: () => void }) {
    return (
        <>
            <Button variant="secondary" onClick={onClose}>
                {whatsappText.optIn.cancel}
            </Button>
            <Button
                type="submit"
                form={id}
                disabled={!state.template}
                loading={state.form.processing}
                loadingLabel={text.sending}
            >
                {text.send}
            </Button>
        </>
    );
}

/** The button that opens the reviewed pt_BR Utility templates in a dialog of their own. */
export function TemplateComposer({ thread, templates, quiet }: ComposerProps) {
    const [open, setOpen] = useState(false);
    const id = useId();
    const close = () => setOpen(false);
    const state = useTemplateForm(thread, templates, close);
    return (
        <>
            <Button
                size="sm"
                variant={quiet ? 'ghost' : 'secondary'}
                className={quiet ? '-ml-3.5' : undefined}
                leadingIcon={<CrmIcon name="form" />}
                data-template-open
                onClick={() => setOpen(true)}
            >
                {chatText.template}
            </Button>
            <Dialog
                open={open}
                onClose={close}
                closeOnBackdrop={false}
                title={chatText.templateTitle}
                description={text.description}
                footer={templates.length > 0 && <ComposerButtons id={id} state={state} onClose={close} />}
            >
                <div data-template-composer>
                    {templates.length === 0 ? (
                        <p className="text-sm text-foreground-muted">{text.empty}</p>
                    ) : (
                        <TemplateForm id={id} state={state} templates={templates} />
                    )}
                </div>
            </Dialog>
        </>
    );
}
