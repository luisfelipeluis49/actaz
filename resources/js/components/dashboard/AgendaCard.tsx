import { Link } from '@inertiajs/react';

import { Card, CardTitle } from '../ui';
import { dashboardLink } from './styles';

/** Entry point to the agenda. The dashboard receives no agenda items, so it links instead of listing. */
export default function AgendaCard() {
    return (
        <Card as="section" aria-labelledby="dashboard-agenda-title" className="p-6">
            <div className="flex items-baseline justify-between gap-4">
                <CardTitle as="h2" id="dashboard-agenda-title">
                    Agenda de hoje
                </CardTitle>
                <Link href="/erp/juridico/agenda" className={`${dashboardLink} text-sm`}>
                    Minha agenda
                </Link>
            </div>
            <p className="mt-1 text-sm text-foreground-muted">
                Audiências, reuniões e tarefas do dia ficam na agenda do escritório.
            </p>
        </Card>
    );
}
