import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { FormField, Input, Notice, Select, Textarea } from '../../ui';
import { CalculationWarnings } from '../CalculationTrail';
import { formatPlainDateBR } from '../calculation';
import { useLivePreview } from '../create/useLivePreview';
import { SoftOffsetField } from '../DeadlineFields';
import { FormDialog, WIDE } from '../FormDialog';
import type { HandBasisOption } from './changes';
import { type DeadlineDetail, deadlinePath } from './types';

/** The forms that change a deadline (#519): another date by hand, or cancel it. Each one keeps its reason. */

type ChangeDialogProps = { deadline: DeadlineDetail; onClose: () => void };

type ReasonProps = { value: string; error?: string; hint?: string; onChange: (value: string) => void };

export function ReasonField({ value, error, hint, onChange }: ReasonProps) {
    return (
        <FormField id="reason" label="Motivo" error={error} hint={hint} required className={WIDE}>
            <Textarea rows={3} maxLength={1000} value={value} onChange={(e) => onChange(e.target.value)} />
        </FormField>
    );
}

type DateData = {
    fatal_deadline: string;
    basis: string;
    soft_offset_days: string;
    reason: string;
};

function DateFields({ form, bases }: { form: InertiaFormProps<DateData>; bases: HandBasisOption[] }) {
    const { data, setData, errors } = form;
    const basis = bases.find(({ value }) => value === data.basis);
    return (
        <>
            <FormField id="fatal_deadline" label="Novo prazo fatal" error={errors.fatal_deadline} required>
                <Input
                    type="date"
                    value={data.fatal_deadline}
                    onChange={(e) => setData('fatal_deadline', e.target.value)}
                />
            </FormField>
            <SoftOffsetField
                value={data.soft_offset_days}
                error={errors.soft_offset_days}
                onChange={(value) => setData('soft_offset_days', value)}
            />
            <FormField
                id="basis"
                label="Fundamento"
                error={errors.basis}
                hint={basis?.legal_basis}
                required
                className={WIDE}
            >
                <Select
                    value={data.basis}
                    onChange={(e) => setData('basis', e.target.value)}
                    placeholder="Selecione…"
                    className="truncate"
                    options={bases.map(({ value, label }) => ({ value, label }))}
                />
            </FormField>
        </>
    );
}

function previewUrl(deadline: DeadlineDetail, data: DateData): string | null {
    if (data.fatal_deadline === '' || data.basis === '') return null;
    const { fatal_deadline, basis, soft_offset_days } = data;
    const params = new URLSearchParams({ fatal_deadline, basis, soft_offset_days: soft_offset_days || '0' });
    return `${deadlinePath(deadline.id)}/data?${params.toString()}`;
}

/** What the new date gives, before it is saved: from which day to which, and what to check. */
function DatePreview({ deadline, data }: { deadline: DeadlineDetail; data: DateData }) {
    const { preview, busy } = useLivePreview(previewUrl(deadline, data));
    if (!preview.ready || busy) return null;
    if ('error' in preview) {
        return (
            <Notice tone="danger" role="alert" className={WIDE}>
                {preview.error}
            </Notice>
        );
    }
    const { fatal_date, soft_date, warnings } = preview.calculation;
    return (
        <div className={`${WIDE} space-y-3`} aria-live="polite">
            <p className="text-sm tabular-nums">
                Prazo fatal: {formatPlainDateBR(deadline.fatal_deadline)} →{' '}
                <strong className="font-semibold">{formatPlainDateBR(fatal_date)}</strong>. Prazo interno:{' '}
                {formatPlainDateBR(soft_date)}.
            </p>
            <CalculationWarnings warnings={warnings} />
        </div>
    );
}

/** The revision when the dialog opened: a refusal brings a fresh deadline and keeps what was typed for the old one. */
const useOpenedRevision = ({ revision }: DeadlineDetail) => useState(revision)[0];

function useSetDate({ deadline, onClose }: ChangeDialogProps) {
    const seen_revision = useOpenedRevision(deadline);
    const form = useForm<DateData>({
        fatal_deadline: '',
        basis: '',
        soft_offset_days: String(deadline.soft_offset_days),
        reason: '',
    });
    const save = () => {
        form.transform((data) => ({
            ...data,
            soft_offset_days: data.soft_offset_days === '' ? null : Number(data.soft_offset_days),
            seen_revision,
        }));
        form.put(`${deadlinePath(deadline.id)}/data`, { preserveScroll: true, onSuccess: onClose });
    };
    return { form, save };
}

export function SetDateDialog({ bases, ...change }: ChangeDialogProps & { bases: HandBasisOption[] }) {
    const { deadline, onClose } = change;
    const { form, save } = useSetDate(change);
    return (
        <FormDialog
            title="Alterar data do prazo"
            description={`Para uma data fixada por decisão ou acordo. Hoje o prazo fatal é ${formatPlainDateBR(deadline.fatal_deadline)}; a contagem anterior fica na memória de cálculo.`}
            form={form}
            onSubmit={save}
            onClose={onClose}
            submitLabel="Alterar data"
        >
            <DateFields form={form} bases={bases} />
            <DatePreview deadline={deadline} data={form.data} />
            <ReasonField
                value={form.data.reason}
                error={form.errors.reason}
                hint="Por exemplo, a decisão que ampliou o prazo e a data dela."
                onChange={(reason) => form.setData('reason', reason)}
            />
        </FormDialog>
    );
}

export function CancelDialog({ deadline, onClose }: ChangeDialogProps) {
    const seen_revision = useOpenedRevision(deadline);
    const form = useForm({ reason: '' });
    const save = () => {
        form.transform((data) => ({ ...data, seen_revision }));
        form.post(`${deadlinePath(deadline.id)}/cancelamento`, { preserveScroll: true, onSuccess: onClose });
    };
    return (
        <FormDialog
            title="Cancelar prazo"
            description="O prazo sai da agenda, dos lembretes e das listas, e não pode ser reaberto. O registro e o histórico ficam."
            form={form}
            onSubmit={save}
            onClose={onClose}
            submitLabel="Cancelar prazo"
            dismissLabel="Voltar"
            tone="danger"
        >
            <ReasonField
                value={form.data.reason}
                error={form.errors.reason}
                hint="Por exemplo, cadastrado no processo errado."
                onChange={(reason) => form.setData('reason', reason)}
            />
        </FormDialog>
    );
}
