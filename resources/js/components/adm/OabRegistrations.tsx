import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { labelFor, oabKindLabels } from '../../i18n/publications';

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

const inputClass =
    'rounded-md border border-slate-300 bg-white px-2 py-1.5 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600 aria-[invalid=true]:border-red-500';

/** A member's OAB registrations (principal and supplementary), used to match DJEN publications (#27). */
export default function OabRegistrations({ memberId, memberName, registrations, sections }: Props) {
    const form = useForm({ number: '', state: '', kind: registrations.length === 0 ? 'principal' : 'supplementary' });
    const prefix = `oab-${memberId}`;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/adm/users/${memberId}/oab`, {
            preserveScroll: true,
            onSuccess: () => form.reset('number', 'state'),
        });
    };

    const errorIds = (['number', 'state', 'kind'] as const)
        .filter((field) => form.errors[field])
        .map((field) => `${prefix}-${field}-error`);

    return (
        <div className="space-y-2">
            {registrations.length > 0 && (
                <ul className="space-y-1">
                    {registrations.map((registration) => (
                        <li key={registration.id} className="flex flex-wrap items-center gap-2">
                            <span className={registration.active ? 'font-medium' : 'text-slate-400 line-through'}>
                                OAB/{registration.state} {registration.number}
                            </span>
                            <span className="text-xs text-slate-500">{labelFor(oabKindLabels, registration.kind)}</span>
                            <button
                                type="button"
                                className="text-xs text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                onClick={() =>
                                    router.patch(
                                        `/adm/oab/${registration.id}`,
                                        { active: !registration.active },
                                        { preserveScroll: true },
                                    )
                                }
                            >
                                {registration.active ? 'Desativar' : 'Reativar'}
                            </button>
                            <button
                                type="button"
                                className="text-xs text-red-700 hover:underline focus-visible:outline-2 focus-visible:outline-red-600"
                                onClick={() => {
                                    if (window.confirm(`Remover OAB/${registration.state} ${registration.number}?`)) {
                                        router.delete(`/adm/oab/${registration.id}`, { preserveScroll: true });
                                    }
                                }}
                            >
                                Remover
                            </button>
                        </li>
                    ))}
                </ul>
            )}

            <form
                onSubmit={submit}
                noValidate
                className="flex flex-wrap items-end gap-2"
                aria-label={`Nova inscrição na OAB de ${memberName}`}
            >
                <label className="sr-only" htmlFor={`${prefix}-number`}>
                    Número da inscrição
                </label>
                <input
                    id={`${prefix}-number`}
                    type="text"
                    inputMode="numeric"
                    placeholder="Número"
                    maxLength={16}
                    value={form.data.number}
                    onChange={(e) => form.setData('number', e.target.value)}
                    aria-invalid={Boolean(form.errors.number)}
                    aria-describedby={form.errors.number ? `${prefix}-number-error` : undefined}
                    className={`${inputClass} w-28`}
                />
                <label className="sr-only" htmlFor={`${prefix}-state`}>
                    Seccional
                </label>
                <select
                    id={`${prefix}-state`}
                    value={form.data.state}
                    onChange={(e) => form.setData('state', e.target.value)}
                    aria-invalid={Boolean(form.errors.state)}
                    aria-describedby={form.errors.state ? `${prefix}-state-error` : undefined}
                    className={inputClass}
                >
                    <option value="">UF</option>
                    {sections.map((section) => (
                        <option key={section} value={section}>
                            {section}
                        </option>
                    ))}
                </select>
                <label className="sr-only" htmlFor={`${prefix}-kind`}>
                    Tipo de inscrição
                </label>
                <select
                    id={`${prefix}-kind`}
                    value={form.data.kind}
                    onChange={(e) => form.setData('kind', e.target.value)}
                    aria-invalid={Boolean(form.errors.kind)}
                    aria-describedby={form.errors.kind ? `${prefix}-kind-error` : undefined}
                    className={inputClass}
                >
                    <option value="principal">Principal</option>
                    <option value="supplementary">Suplementar</option>
                </select>
                <button
                    type="submit"
                    disabled={form.processing}
                    className="rounded-md bg-slate-800 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-700 disabled:opacity-60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                >
                    Adicionar
                </button>
            </form>
            {errorIds.length > 0 && (
                <div className="space-y-0.5">
                    {(['number', 'state', 'kind'] as const).map(
                        (field) =>
                            form.errors[field] && (
                                <p key={field} id={`${prefix}-${field}-error`} className="text-xs text-red-700">
                                    {form.errors[field]}
                                </p>
                            ),
                    )}
                </div>
            )}
        </div>
    );
}
