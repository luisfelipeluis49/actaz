import { Head, usePage } from '@inertiajs/react';

import { AskCard } from '../../components/dashboard/AskCard';
import { FirstSteps, type FirstStep } from '../../components/dashboard/FirstSteps';
import { HomeAgenda } from '../../components/dashboard/HomeAgenda';
import { HomeDeadlines } from '../../components/dashboard/HomeDeadlines';
import { HomePublications } from '../../components/dashboard/HomePublications';
import { HomeReviews, type PublicationOps } from '../../components/dashboard/HomeReviews';
import { HomeStalled, type StagnationSummary } from '../../components/dashboard/HomeStalled';
import { KpiRow } from '../../components/dashboard/KpiRow';
import type {
    AgendaSpan,
    HomeAgendaItem,
    HomeDeadline,
    HomePublication,
    Kpis,
    Today,
} from '../../components/dashboard/types';
import StaleTribunals, { UnsearchedCases } from '../../components/publications/StaleTribunals';
import { cn, EmptyState } from '../../components/ui';
import { dateLine, greeting, inicioText } from '../../i18n/inicio';
import type { ErpPageProps } from '../../layouts/erp/useShell';
import ErpLayout from '../../layouts/ErpLayout';

type DashboardProps = {
    firm: { id: number; name: string; slug: string };
    today: Today;
    /** Only for administrators, until every step is done or the list is hidden. */
    first_steps: FirstStep[] | null;
    kpis: Kpis;
    deadlines: HomeDeadline[] | null;
    /** Open deadlines without anybody who can answer for them. */
    deadlines_waiting: number | null;
    publications: HomePublication[] | null;
    agenda: HomeAgendaItem[] | null;
    agenda_span: AgendaSpan;
    /** The last day `agenda` covers. */
    agenda_until: string;
    stagnation_alerts: StagnationSummary | null;
    publication_ops: PublicationOps | null;
};

function usePermission() {
    const { auth } = usePage<ErpPageProps>().props;
    return (name: string) => Boolean(auth?.is_administrator) || Boolean(auth?.permissions?.includes(name));
}

/** Deadlines beside what arrived and who can help; one column when only one side has something to show. */
function Lists({ deadlines, deadlines_waiting, publications, today }: DashboardProps) {
    const may = usePermission();
    const canAsk = may('agentes.usar');
    const aside = canAsk || publications !== null;
    return (
        <div className={cn('grid gap-4', deadlines && aside && 'xl:grid-cols-[3fr_2fr]')}>
            {deadlines && (
                <HomeDeadlines
                    deadlines={deadlines}
                    waiting={deadlines_waiting ?? 0}
                    today={today.date}
                    canCreate={may('law.cases.manage')}
                />
            )}
            {aside && (
                <div className="flex min-w-0 flex-col gap-4">
                    {canAsk && <AskCard />}
                    {publications && <HomePublications publications={publications} />}
                </div>
            )}
        </div>
    );
}

const seesNothing = ({ kpis, deadlines, publications, agenda }: DashboardProps) =>
    [...Object.values(kpis), deadlines, publications, agenda].every((block) => block === null);

/** Where the day starts: what is due, what arrived, what is next and who can help (#392). */
export default function Dashboard(props: DashboardProps) {
    const { firm, today, kpis, agenda, agenda_span, agenda_until, stagnation_alerts, publication_ops } = props;
    const may = usePermission();
    return (
        <ErpLayout firmName={firm.name} title={greeting(today)} lead={dateLine(today)}>
            <Head title="Início — ActaZ" />
            <div className="grid gap-6">
                {props.first_steps && <FirstSteps steps={props.first_steps} />}
                <KpiRow kpis={kpis} today={today.date} />
                {publication_ops && <StaleTribunals tribunals={publication_ops.stale_tribunals} />}
                {publication_ops && <UnsearchedCases count={publication_ops.unsearched_cases} />}
                <Lists {...props} />
                {!may('agentes.usar') && seesNothing(props) && (
                    <EmptyState title={inicioText.nothing.title}>{inicioText.nothing.body}</EmptyState>
                )}
                {agenda && <HomeAgenda items={agenda} span={agenda_span} from={today.date} until={agenda_until} />}
                <div className="grid gap-4 empty:hidden xl:grid-cols-2">
                    {publication_ops && <HomeReviews ops={publication_ops} />}
                    {stagnation_alerts && <HomeStalled summary={stagnation_alerts} />}
                </div>
            </div>
        </ErpLayout>
    );
}
