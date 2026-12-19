import { router } from '@inertiajs/react';
import { useCallback, useState } from 'react';

import type { FieldErrors } from './types';

type Method = 'post' | 'patch' | 'delete';
type Payload = Record<string, string | number | boolean | string[] | null>;

/**
 * One Inertia request with its own loading flag and field errors, so two forms that share keys
 * (`name`, `url`, `events`) never show each other's validation messages.
 */
export function useSubmit() {
    const [processing, setProcessing] = useState(false);
    const [errors, setErrors] = useState<FieldErrors>({});

    const submit = useCallback((method: Method, url: string, data: Payload = {}, onSuccess?: () => void) => {
        const options = {
            preserveScroll: true,
            onStart: () => setProcessing(true),
            onFinish: () => setProcessing(false),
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
    }, []);

    return { submit, processing, errors, setErrors };
}
