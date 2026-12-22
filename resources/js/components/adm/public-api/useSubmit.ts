import { router } from '@inertiajs/react';
import { useState } from 'react';

import { useSubmitOnce } from '../../law/useSubmitOnce';
import type { FieldErrors } from './types';

type Method = 'post' | 'patch' | 'delete';
type Payload = Record<string, string | number | boolean | string[] | null>;

/**
 * One Inertia request with its own loading flag and field errors, so two forms that share keys
 * (`name`, `url`, `events`) never show each other's validation messages.
 */
export function useSubmit() {
    const { submitting: processing, start, finish } = useSubmitOnce();
    const [errors, setErrors] = useState<FieldErrors>({});

    const submit = (method: Method, url: string, data: Payload = {}, onSuccess?: () => void) => {
        if (!start()) return;
        const options = {
            preserveScroll: true,
            onFinish: finish,
            onError: (next: FieldErrors) => setErrors(next),
            onSuccess: () => {
                setErrors({});
                onSuccess?.();
            },
        };
        if (method === 'delete') {
            router.delete(url, options);
        } else {
            router[method](url, data, options);
        }
    };

    return { submit, processing, errors, setErrors };
}
