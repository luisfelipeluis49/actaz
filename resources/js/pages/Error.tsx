import { Head } from '@inertiajs/react';

import { StandaloneShell } from '../components/erp/StandaloneShell';
import { ptBR } from '../i18n/pt-BR';
import { errorMessage } from '../lib/error-message.js';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

export default function Error({ error }: Props) {
    const message = errorMessage(error, ptBR.errors);

    return (
        <>
            <Head title={`${error.status} · ${message}`} />
            <StandaloneShell className="flex items-center justify-center px-6">
                <main className="flex items-center gap-4 text-foreground-muted">
                    <span className="border-r border-border pr-4 font-serif text-2xl text-foreground tabular-nums">
                        {error.status}
                    </span>
                    <p className="text-sm">{message}</p>
                </main>
            </StandaloneShell>
        </>
    );
}
