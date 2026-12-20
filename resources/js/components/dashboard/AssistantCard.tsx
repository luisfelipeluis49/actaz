import { Link } from '@inertiajs/react';

import { cn } from '../ui';

/** Dark-forest call to action for the legal assistant. Rendered only when the user may open it. */
export default function AssistantCard() {
    return (
        <section
            aria-labelledby="dashboard-assistant-title"
            className="rounded-card bg-primary p-6 text-primary-foreground shadow-elev-1"
        >
            <h2 id="dashboard-assistant-title" className="font-serif text-xl leading-tight">
                Assistente jurídico
            </h2>
            <p className="mt-2 text-sm opacity-90">
                Resume intimações, explica decisões e prepara minutas. Toda resposta cita a fonte, e nada sai do
                escritório sem a sua aprovação.
            </p>
            <Link
                href="/erp/juridico/agentes"
                className={cn(
                    'ax-focus-ring mt-4 inline-flex min-h-11 items-center gap-2 rounded-pill bg-highlight px-4 text-sm',
                    'font-semibold text-highlight-foreground hover:opacity-90',
                )}
            >
                Abrir o assistente <span aria-hidden="true">→</span>
            </Link>
        </section>
    );
}
