import { useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useId } from 'react';

import { practiceAreas } from '../../../i18n/crm';
import { minimumText as text } from '../../../i18n/proposals';
import { Button, Dialog, FormField, Input, Notice, Select } from '../../ui';
import { AmountField } from './AmountField';
import { type Minimum, minimumPath } from './types';

const areas = Object.entries(practiceAreas).map(([value, label]) => ({ value, label }));
const here = { preserveScroll: true, preserveState: true } as const;

type FrameProps = {
    open: boolean;
    onClose: () => void;
    title: string;
    submit: string;
    saving: boolean;
    onSubmit: () => void;
    children: ReactNode;
};

/** A small form in a dialog: it stays open until the server takes what is in it. */
function FormDialog({ open, onClose, title, submit, saving, onSubmit, children }: FrameProps) {
    const id = useId();
    const send = (event: FormEvent) => {
        event.preventDefault();
        onSubmit();
    };
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                {text.cancel}
            </Button>
            <Button type="submit" form={id} loading={saving}>
                {submit}
            </Button>
        </>
    );
    return (
        <Dialog open={open} onClose={onClose} title={title} footer={footer} closeOnBackdrop={false}>
            <form id={id} onSubmit={send} className="space-y-4">
                {children}
            </form>
        </Dialog>
    );
}

type MinimumDialogProps = {
    open: boolean;
    onClose: () => void;
    /** None: a new one. */
    minimum?: Minimum;
    states: string[];
    defaultUf: string | null;
};

function useMinimumForm({ minimum, defaultUf, onClose }: MinimumDialogProps) {
    const form = useForm({
        uf: minimum?.uf ?? defaultUf ?? '',
        service: minimum?.service ?? '',
        practice_area: minimum?.practice_area ?? null,
        minimum_cents: minimum?.minimum_cents ?? null,
    });
    function save() {
        const options = { ...here, onSuccess: onClose };
        if (minimum) form.patch(`${minimumPath}/${minimum.id}`, options);
        else form.post(minimumPath, options);
    }
    return { form, save };
}

type MinimumForm = ReturnType<typeof useMinimumForm>['form'];

function MinimumFields({ form, states }: { form: MinimumForm; states: string[] }) {
    const { data, errors, setData } = form;
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField label={text.uf} error={errors.uf} required>
                <Select
                    value={data.uf}
                    placeholder={text.choose}
                    options={states.map((state) => ({ value: state, label: state }))}
                    onChange={({ target }) => setData('uf', target.value)}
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
            <AmountField
                label={text.minimum}
                required
                error={errors.minimum_cents}
                value={data.minimum_cents}
                onChange={(minimum_cents) => setData('minimum_cents', minimum_cents)}
            />
        </div>
    );
}

/** Render it with a key per service: its fields start from the one it is given. */
export function MinimumDialog(props: MinimumDialogProps) {
    const { open, onClose, minimum, states } = props;
    const { form, save } = useMinimumForm(props);
    return (
        <FormDialog
            {...{ open, onClose }}
            title={minimum ? text.editTitle : text.add}
            submit={minimum ? text.save : text.create}
            saving={form.processing}
            onSubmit={save}
        >
            <FormField label={text.service} error={form.errors.service} required>
                <Input
                    maxLength={120}
                    autoComplete="off"
                    value={form.data.service}
                    onChange={({ target }) => form.setData('service', target.value)}
                />
            </FormField>
            <MinimumFields form={form} states={states} />
        </FormDialog>
    );
}

type UfDialogProps = { open: boolean; onClose: () => void; states: string[]; defaultUf: string | null };

export function FirmUfDialog({ open, onClose, states, defaultUf }: UfDialogProps) {
    const form = useForm({ uf: defaultUf ?? '' });
    const { uf: problem, ...others } = form.errors as Record<string, string | undefined>;
    const problems = Object.values(others).filter(Boolean);
    const save = () => form.patch('/erp/crm/propostas/uf-padrao', { ...here, onSuccess: onClose });
    return (
        <FormDialog
            {...{ open, onClose }}
            title={text.firmUfTitle}
            submit={text.saveUf}
            saving={form.processing}
            onSubmit={save}
        >
            {problems.length > 0 && <Notice tone="danger">{problems.join(' ')}</Notice>}
            <FormField label={text.uf} hint={text.firmUfHint} error={problem} required>
                <Select
                    value={form.data.uf}
                    placeholder={text.choose}
                    options={states.map((state) => ({ value: state, label: state }))}
                    onChange={({ target }) => form.setData('uf', target.value)}
                />
            </FormField>
        </FormDialog>
    );
}
