import { useState } from 'react';

import type { Filters } from '../ui';

/** For a list the page already has in full: the same bar as anywhere, answered here and not by the server. */
export function useLocalFilters(names: readonly string[]): Filters {
    const none = () => Object.fromEntries(names.map((name) => [name, '']));
    const [values, setValues] = useState<Record<string, string>>(none);
    const set = (name: string, value: string) => setValues((last) => ({ ...last, [name]: value }));
    const isActive = (name: string) => Boolean(values[name]);
    return {
        values,
        set,
        type: set,
        apply: () => undefined,
        clear: () => setValues(none),
        isActive,
        active: names.some(isActive),
    };
}
