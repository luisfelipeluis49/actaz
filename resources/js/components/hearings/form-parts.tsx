import { router } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { Button, Dialog, type DialogSize, FormField, Select, useConfirm } from '@/components/ui';

import { hearingStrings as t } from '../../i18n/hearings';
import { AssigneePicker } from '../deadlines/AssigneePicker';
import type { CaseOption } from './types';

/** Shared controls for the hearing, examination and deadline dialogs (#30, #103). */

interface FooterProps {
    formId: string;
    processing: boolean;
    onClose: () => void;
    submitLabel?: string;
    /** Renders "Excluir" on the left when set. */
    onDelete?: () => void;
    /** Hides the submit button (e.g. no rule to apply). */
    hideSubmit?: boolean;
}

/** Dialog footer: the submit button targets the form by id, since the footer sits outside it. */
export function DialogFooter({
    formId,
    processing,
    onClose,
    submitLabel = 'Salvar',
    onDelete,
    hideSubmit,
}: FooterProps) {
    return (
        <div className="flex w-full flex-wrap items-center justify-between gap-2">
            <div>
                {onDelete && (
                    <Button variant="danger" onClick={onDelete}>
                        Excluir
                    </Button>
                )}
            </div>
            <div className="flex gap-2">
                <Button variant="secondary" onClick={onClose}>
                    Cancelar
                </Button>
                {!hideSubmit && (
                    <Button type="submit" form={formId} disabled={processing}>
                        {submitLabel}
                    </Button>
                )}
            </div>
        </div>
    );
}

interface ChoiceProps {
    id: string;
    label: string;
    value: string;
    onChange: (value: string) => void;
    error?: string;
    hint?: string;
    autoFocus?: boolean;
}

/** A select over a `value → label` map (types, statuses, modes). */
export function LabelSelectField({ labels, ...props }: ChoiceProps & { labels: Record<string, string> }) {
    return (
        <FormField id={props.id} label={props.label} error={props.error} hint={props.hint}>
            <Select
                value={props.value}
                onChange={(e) => props.onChange(e.target.value)}
                data-autofocus={props.autoFocus || undefined}
                options={Object.entries(labels).map(([value, label]) => ({
                    value,
                    label,
                }))}
            />
        </FormField>
    );
}

type ResponsibleProps = Omit<ChoiceProps, 'hint' | 'autoFocus'> & {
    caseId: string;
    /** The stored event, when one is being edited. */
    held: { legal_case_id: number; responsible_user_id: number | null; responsible_name: string | null } | null;
};

/** Who answers for a hearing or an examination: people who see its case, and whoever holds it now (#519). */
export function ResponsibleField({ caseId, held, onChange, ...props }: ResponsibleProps) {
    const { responsible_user_id: id, responsible_name: name } = held ?? {};
    const sameCase = String(held?.legal_case_id) === caseId;
    return (
        <AssigneePicker
            {...props}
            caseId={caseId}
            purpose="court_event"
            holder={sameCase && id && name ? { id, name } : null}
            onChange={(value) => onChange(value)}
        />
    );
}

const caseLabel = (legalCase: CaseOption) =>
    legalCase.case_number ? `${legalCase.case_number} — ${legalCase.title}` : legalCase.title;

/** Case picker for the agenda-wide pages, where the dialog is not tied to one dossier. */
export function CaseSelectField({ cases, ...props }: ChoiceProps & { cases: CaseOption[] }) {
    return (
        <FormField id={props.id} label={`${t.fields.case}*`} error={props.error}>
            <Select
                value={props.value}
                onChange={(e) => props.onChange(e.target.value)}
                data-autofocus
                placeholder={t.selectCase}
                options={cases.map((legalCase) => ({
                    value: String(legalCase.id),
                    label: caseLabel(legalCase),
                }))}
            />
        </FormField>
    );
}

interface FormDialogProps extends Omit<FooterProps, 'formId'> {
    formId: string;
    title: string;
    size?: DialogSize;
    onSubmit: (event: FormEvent) => void;
    children: ReactNode;
}

/** A form inside the design-system Dialog; backdrop clicks never discard typed data. */
export function FormDialog({ formId, title, size = 'lg', onSubmit, children, ...footer }: FormDialogProps) {
    return (
        <Dialog
            open
            size={size}
            title={title}
            onClose={footer.onClose}
            closeOnBackdrop={false}
            footer={<DialogFooter formId={formId} {...footer} />}
        >
            <form id={formId} onSubmit={onSubmit} noValidate className="flex flex-col gap-4">
                {children}
            </form>
        </Dialog>
    );
}

interface Saver {
    put: (url: string, options: { preserveScroll: boolean; onSuccess: () => void }) => void;
    post: (url: string, options: { preserveScroll: boolean; onSuccess: () => void }) => void;
}

/**
 * Submit (PUT `base/id` when editing, else POST `base`) and confirmed delete for a create-or-edit dialog. Both keep
 * the scroll position and close the dialog on success.
 */
export function useCrudHandlers(
    form: Saver,
    base: string,
    id: number | null,
    confirmText: string,
    onClose: () => void,
) {
    const confirm = useConfirm();
    const options = { preserveScroll: true, onSuccess: onClose };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (id !== null) form.put(`${base}/${id}`, options);
        else form.post(base, options);
    };
    const destroy = async () => {
        if (id === null) return;
        if (await confirm({ title: confirmText, confirmLabel: 'Excluir', tone: 'danger' })) {
            router.delete(`${base}/${id}`, options);
        }
    };
    return { submit, destroy: id !== null ? destroy : undefined };
}
