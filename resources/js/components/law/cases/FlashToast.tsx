import { usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import { useToast } from '@/components/ui';

/** What the server says about a save, where the person is looking: at the top of a long page nobody would see it. */
export default function FlashToast() {
    const page = usePage<{ status?: string }>();
    const { notify } = useToast();
    useEffect(() => {
        const { status } = page.props;
        if (status) notify({ title: status, tone: 'success' });
    }, [page, notify]);
    return null;
}
