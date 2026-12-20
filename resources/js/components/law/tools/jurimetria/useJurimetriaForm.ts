import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { JURIMETRIA_PATH, type JurimetriaFilters } from './types';

/** One GET form shared by the filter bar and the estimate picker, so both keep every query field. */
export function useJurimetriaForm(filters: JurimetriaFilters) {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const form = useForm({
        de: filters.de,
        ate: filters.ate,
        responsavel: filters.responsavel === null ? '' : String(filters.responsavel),
        polo: filters.polo ?? '',
        processo: filters.processo === null ? '' : String(filters.processo),
    });
    const fieldErrors = { ...errors, ...form.errors } as Record<string, string | undefined>;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.get(JURIMETRIA_PATH, { preserveScroll: true, preserveState: true });
    }

    return { form, fieldErrors, submit };
}

export type JurimetriaForm = ReturnType<typeof useJurimetriaForm>;
