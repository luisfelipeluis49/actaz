import { router, useForm } from '@inertiajs/react';
import type { ChangeEvent, FormEvent } from 'react';

import { labelFor, oabKindLabels } from '../../i18n/publications';
import { Button, cn, Input, Select } from '../ui';
import { useGuardedVisit } from './useGuardedVisit';

export interface OabRegistration {
    id: number;
    number: string;
    state: string;
    kind: string;
    active: boolean;
}

interface Props {
    memberId: number;
    memberName: string;
    registrations: OabRegistration[];
    sections: string[];
}

const FIELDS = ['number', 'state', 'kind'] as const;
type Field = (typeof FIELDS)[number];

const linkButton = 'ax-focus-ring rounded-control text-xs font-medium underline-offset-2 hover:underline';

function RegistrationItem({ registration }: { registration: OabRegistration }) {
    const label = `OAB/${registration.state} ${registration.number}`;
    const { submitting, run } = useGuardedVisit();
    const url = `/adm/oab/${registration.id}`;
    const toggle = () =>
        run((done) => router.patch(url, { active: !registration.active }, { preserveScroll: true, ...done }));
    const remove = () =>
        run((done) => router.delete(url, { preserveScroll: true, ...done }), {
            title: `Remover ${label}?`,
            confirmLabel: 'Remover',
            tone: 'danger',
        });
    return (
        <li className="flex flex-wrap items-center gap-2">
            <span
                className={registration.active ? 'font-medium text-foreground' : 'text-foreground-muted line-through'}
            >
                {label}
            </span>
            <span className="text-xs text-foreground-muted">{labelFor(oabKindLabels, registration.kind)}</span>
            <button type="button" aria-disabled={submitting} className={cn(linkButton, 'text-info')} onClick={toggle}>
                {registration.active ? 'Desativar' : 'Reativar'}
            </button>
            <button type="button" aria-disabled={submitting} className={cn(linkButton, 'text-danger')} onClick={remove}>
                Remover
            </button>
        </li>
    );
}

type OabForm = ReturnType<typeof useOabForm>;

function useOabForm(memberId: number, hasRegistrations: boolean) {
    const form = useForm({ number: '', state: '', kind: hasRegistrations ? 'supplementary' : 'principal' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/adm/users/${memberId}/oab`, {
            preserveScroll: true,
            onSuccess: () => form.reset('number', 'state'),
        });
    };
    return { form, submit };
}

/** Wires a control to its value, setter and error paragraph (`{prefix}-{field}-error`). */
function fieldProps(form: OabForm['form'], prefix: string, field: Field) {
    const error = form.errors[field];
    return {
        id: `${prefix}-${field}`,
        value: form.data[field],
        onChange: (e: ChangeEvent<HTMLInputElement | HTMLSelectElement>) => form.setData(field, e.target.value),
        'aria-invalid': Boolean(error),
        'aria-describedby': error ? `${prefix}-${field}-error` : undefined,
    };
}

const KIND_OPTIONS = [
    { value: 'principal', label: 'Principal' },
    { value: 'supplementary', label: 'Suplementar' },
];

function SrLabel({ htmlFor, children }: { htmlFor: string; children: string }) {
    return (
        <label className="sr-only" htmlFor={htmlFor}>
            {children}
        </label>
    );
}

type FormProps = {
    oab: OabForm;
    prefix: string;
    memberName: string;
    sections: string[];
};

function AddRegistrationForm({ oab, prefix, memberName, sections }: FormProps) {
    const { form, submit } = oab;
    const label = `Nova inscrição na OAB de ${memberName}`;
    return (
        <form onSubmit={submit} noValidate className="flex flex-wrap items-end gap-2" aria-label={label}>
            <SrLabel htmlFor={`${prefix}-number`}>Número da inscrição</SrLabel>
            <div className="w-28">
                <Input
                    {...fieldProps(form, prefix, 'number')}
                    type="text"
                    inputMode="numeric"
                    placeholder="Número"
                    maxLength={16}
                />
            </div>
            <SrLabel htmlFor={`${prefix}-state`}>Seccional</SrLabel>
            <div className="w-24">
                <Select
                    {...fieldProps(form, prefix, 'state')}
                    options={[
                        { value: '', label: 'UF' },
                        ...sections.map((section) => ({ value: section, label: section })),
                    ]}
                />
            </div>
            <SrLabel htmlFor={`${prefix}-kind`}>Tipo de inscrição</SrLabel>
            <Select {...fieldProps(form, prefix, 'kind')} options={KIND_OPTIONS} />
            <Button type="submit" size="sm" disabled={form.processing}>
                Adicionar
            </Button>
        </form>
    );
}

function FieldErrors({ form, prefix }: { form: OabForm['form']; prefix: string }) {
    if (!FIELDS.some((field) => form.errors[field])) return null;
    return (
        <div className="space-y-0.5">
            {FIELDS.map(
                (field) =>
                    form.errors[field] && (
                        <p key={field} id={`${prefix}-${field}-error`} className="text-xs font-medium text-danger">
                            {form.errors[field]}
                        </p>
                    ),
            )}
        </div>
    );
}

/** A member's OAB registrations (principal and supplementary), used to match DJEN publications (#27). */
export default function OabRegistrations({ memberId, memberName, registrations, sections }: Props) {
    const oab = useOabForm(memberId, registrations.length > 0);
    const prefix = `oab-${memberId}`;
    return (
        <div className="space-y-2">
            {registrations.length > 0 && (
                <ul className="space-y-1">
                    {registrations.map((registration) => (
                        <RegistrationItem key={registration.id} registration={registration} />
                    ))}
                </ul>
            )}
            <AddRegistrationForm oab={oab} prefix={prefix} memberName={memberName} sections={sections} />
            <FieldErrors form={oab.form} prefix={prefix} />
        </div>
    );
}
