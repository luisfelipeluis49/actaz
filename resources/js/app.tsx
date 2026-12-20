import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import { erpLayoutFor } from './layouts/erp/ErpShell';

void createInertiaApp({
    serverHead: true,
    // ERP pages share one persistent shell, so a visit swaps only the content (#379).
    layout: (name) => erpLayoutFor(name),
    progress: {
        color: '#45d882',
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
