import { Head } from '@inertiajs/react';

import { AuthCard } from '../../components/erp/StandaloneShell';
import { ptBR } from '../../i18n/pt-BR';

const text = ptBR.accessEnded;

/** Whoever reads this may no longer be the member, so it names neither the firm nor the person. */
export default function AccessEnded({ suspended }: { suspended: boolean }) {
    const title = suspended ? text.suspendedTitle : text.endedTitle;
    return (
        <AuthCard title={title}>
            <Head title={`${title} — ${ptBR.appName}`} />
            <div className="mt-4 space-y-4 text-sm text-foreground">
                <p>{suspended ? text.suspendedText : text.endedText}</p>
                <p className="text-foreground-muted">{text.otherFirm}</p>
                {/* A full page load, because the session behind this page has ended. */}
                <a href="/login" className="ax-focus-ring inline-block rounded-control font-medium underline">
                    {text.signIn}
                </a>
            </div>
        </AuthCard>
    );
}
