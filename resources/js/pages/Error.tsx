import { Head } from '@inertiajs/react';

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
            <div className="flex min-h-screen items-center justify-center bg-white px-6 text-[#1b1b18]">
                <main className="flex items-center gap-4 text-[#706f6c]">
                    <span className="border-r border-[#1b1b18]/10 pr-4 text-lg font-medium text-[#1b1b18]">
                        {error.status}
                    </span>
                    <p className="text-sm">{message}</p>
                </main>
            </div>
        </>
    );
}
