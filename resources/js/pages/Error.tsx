import { Head, usePage } from '@inertiajs/react';

import { AuthCard } from '../components/erp/StandaloneShell';
import { Button, buttonClasses } from '../components/ui';
import { ptBR } from '../i18n/pt-BR';
import { areaOf, errorWords, type ServerError, statusOf } from '../lib/error-page';

/** Statuses that another try of the same page can mend. */
const WORTH_RELOADING = new Set([409, 419, 500, 503]);

function Ways({ status }: { status: number }) {
    const { url } = usePage();
    const text = ptBR.errorActions;
    const home = text.home[areaOf(url)];
    const canGoBack = typeof window !== 'undefined' && window.history.length > 1;
    return (
        <div className="mt-6 flex flex-wrap gap-3">
            <a href={home.href} className={buttonClasses()}>
                {home.label}
            </a>
            {WORTH_RELOADING.has(status) && (
                <Button variant="secondary" onClick={() => window.location.reload()}>
                    {text.reload}
                </Button>
            )}
            {canGoBack && (
                <Button variant="ghost" onClick={() => window.history.back()}>
                    {text.back}
                </Button>
            )}
        </div>
    );
}

export default function Error({ error }: { error: ServerError }) {
    const status = statusOf(error);
    const { title, detail, reason } = errorWords(error, ptBR.errors);
    return (
        <AuthCard title={title} subtitle={`Erro ${status}`}>
            <Head title={`${status} · ${title}`} />
            {reason && <p className="mt-4 text-sm font-medium text-foreground">{reason}</p>}
            <p className="mt-3 text-sm text-foreground-muted">{detail}</p>
            <Ways status={status} />
        </AuthCard>
    );
}
