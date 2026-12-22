import { useState } from 'react';

import type { Filters } from '../../../ui';

/** `useFilters` for a list the page already holds: a choice hides rows, and asks nothing of the server. */
export function useLocalFilters(start: Filters['values']): Filters {
    const [values, setValues] = useState(start);
    const set = (name: string, value: string) => setValues((now) => ({ ...now, [name]: value }));
    const isActive = (name: string) => values[name] !== '';
    return {
        values,
        set,
        type: set,
        apply: () => undefined,
        clear: () => setValues((now) => Object.fromEntries(Object.keys(now).map((name) => [name, '']))),
        isActive,
        active: Object.keys(values).some(isActive),
    };
}
