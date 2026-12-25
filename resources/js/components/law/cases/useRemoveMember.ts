import { router } from '@inertiajs/react';
import { useState } from 'react';

/** Takes a person off the list of a case, and keeps the reason when the server refuses. */
export default function useRemoveMember(caseId: number) {
    const [refused, setRefused] = useState<string | null>(null);
    const remove = (userId: number) => {
        setRefused(null);
        router.delete(`/erp/juridico/cases/${caseId}/membros/${userId}`, {
            preserveScroll: true,
            preserveState: 'errors',
            onError: (errors) => setRefused(errors.user_id ?? Object.values(errors)[0] ?? null),
        });
    };
    return { remove, refused };
}
