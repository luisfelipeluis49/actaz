import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatIsoDateBR } from '../../../i18n/cases';
import { actKindOptions, explanationText, sourceKindLabel, truncatePreview } from '../../../i18n/caseActExplanations';
import { Button, FormField, Select } from '../../ui';
import type { ExplainableActView } from './types';

const t = explanationText.generate;

type GenerateData = { act: string; act_kind: string };
type GenerateErrors = Record<string, string | undefined>;

function actKey(act: Pick<ExplainableActView, 'source_kind' | 'source_id'>): string {
    return `${act.source_kind}:${act.source_id}`;
}

function actOptionLabel(act: ExplainableActView): string {
    const date = act.act_date ? formatIsoDateBR(act.act_date) : explanationText.meta.noDate;
    return `${sourceKindLabel(act.source_kind)} · ${date} — ${truncatePreview(act.preview)}`;
}

/** Splits `publication:12` back into the payload the store handler validates. */
function toPayload(data: GenerateData) {
    const [sourceKind, sourceId] = data.act.split(':');
    return { source_kind: sourceKind, source_id: Number(sourceId), act_kind: data.act_kind || null };
}

function FormErrors({ errors }: { errors: GenerateErrors }) {
    const messages = [
        ...new Set(
            Object.entries(errors)
                .filter(([key, msg]) => key !== 'act' && key !== 'act_kind' && Boolean(msg))
                .map(([, msg]) => msg as string),
        ),
    ];
    if (messages.length === 0) return null;
    return (
        <p role="alert" className="text-sm text-danger sm:col-span-2">
            {messages.join(' ')}
        </p>
    );
}

interface FieldsProps {
    acts: ExplainableActView[];
    data: GenerateData;
    errors: GenerateErrors;
    setField: (field: keyof GenerateData, value: string) => void;
}

function GenerateFields({ acts, data, errors, setField }: FieldsProps) {
    return (
        <>
            <FormField label={t.actLabel} hint={t.actHint} error={errors.act} required className="sm:col-span-2">
                <Select
                    name="act"
                    value={data.act}
                    onChange={(e) => setField('act', e.target.value)}
                    placeholder={t.actPlaceholder}
                    options={acts.map((act) => ({ value: actKey(act), label: actOptionLabel(act) }))}
                />
            </FormField>
            <FormField label={t.kindLabel} hint={t.kindHint} error={errors.act_kind}>
                <Select
                    name="act_kind"
                    value={data.act_kind}
                    onChange={(e) => setField('act_kind', e.target.value)}
                    placeholder={t.kindPlaceholder}
                    options={actKindOptions}
                />
            </FormField>
        </>
    );
}

function useGenerateForm(caseId: number) {
    const form = useForm<GenerateData>({ act: '', act_kind: '' });
    const errors = form.errors as GenerateErrors;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.act) {
            form.setError('act', t.actRequired);
            return;
        }
        form.clearErrors();
        form.transform(toPayload);
        form.post(`/erp/juridico/cases/${caseId}/explicacoes`, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
        });
    };
    return { form, errors, submit };
}

/** "Gerar rascunho": picks one recent publication or movement and asks the server for a guarded draft. */
export default function GenerateDraftForm({ caseId, acts }: { caseId: number; acts: ExplainableActView[] }) {
    const { form, errors, submit } = useGenerateForm(caseId);
    return (
        <form
            onSubmit={submit}
            noValidate
            aria-label={t.title}
            className="grid gap-4 rounded-card border border-border bg-surface-subtle p-4 sm:grid-cols-2"
        >
            <h3 className="text-sm font-semibold text-foreground sm:col-span-2">{t.title}</h3>
            <GenerateFields
                acts={acts}
                data={form.data}
                errors={errors}
                setField={(field, value) => form.setData(field, value)}
            />
            <div className="flex items-end">
                <Button type="submit" disabled={form.processing}>
                    {form.processing ? t.submitting : t.submit}
                </Button>
            </div>
            <FormErrors errors={errors} />
        </form>
    );
}
