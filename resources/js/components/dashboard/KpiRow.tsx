import { type ReactNode, useState } from 'react';

import { hours, inicioText, shortHours, shortMoney, weekdayAndDate } from '../../i18n/inicio';
import { Swap } from '../motion';
import { Stat, type StatTone } from '../ui';
import { type Bar, DayBars, type OnPoint, type Point, ShareBar } from './DayBars';
import type { Kpis } from './types';

const text = inicioText.kpis;
const SHOWN = 4;

type Tile = {
    key: string;
    label: string;
    value: string;
    hint: string;
    href: string;
    tone?: StatTone;
    /** The small chart, and the same in words for assistive technology. */
    chart?: (onPoint: OnPoint) => ReactNode;
    details?: string;
};

type Maker = (kpis: Kpis, today: string) => Tile | null;

const inWords = (bars: Bar[]) => bars.map((bar) => bar.text).join('; ');

function fatalDeadlines({ fatal_deadlines: kpi }: Kpis, today: string): Tile | null {
    if (!kpi) return null;
    const bars = kpi.days.map(({ date, count }) => ({
        date,
        value: count,
        short: String(count),
        text: `${weekdayAndDate(date)}: ${text.deadlines(count)}`,
    }));
    const upcoming = kpi.next_date ? text.nextFatal(kpi.next_date) : text.noDeadlines;
    return {
        key: 'fatal',
        label: text.fatal,
        value: String(kpi.count),
        hint: kpi.overdue > 0 ? text.overdue(kpi.overdue) : upcoming,
        href: '/erp/juridico/prazos',
        tone: kpi.count + kpi.overdue > 0 ? 'danger' : 'neutral',
        chart: (onPoint) => <DayBars bars={bars} today={today} tone="danger" onPoint={onPoint} />,
        details: inWords(bars),
    };
}

function newPublications({ new_publications: kpi }: Kpis, today: string): Tile | null {
    if (!kpi) return null;
    const bars = kpi.days.map(({ date, count }) => ({
        date,
        value: count,
        short: String(count),
        text: `${weekdayAndDate(date)}: ${text.publicationsOf(count)}`,
    }));
    const recent = kpi.days.reduce((sum, day) => sum + day.count, 0);
    return {
        key: 'publications',
        label: text.publications,
        value: String(kpi.count),
        hint: kpi.count === 0 ? text.allRead : text.recentPublications(recent),
        href: '/erp/juridico/publicacoes?status=new',
        chart: (onPoint) => <DayBars bars={bars} today={today} onPoint={onPoint} />,
        details: inWords(bars),
    };
}

function hoursOfWeek({ hours_week: kpi }: Kpis, today: string): Tile | null {
    if (!kpi) return null;
    const bars = kpi.days.map(({ date, minutes }) => ({
        date,
        value: minutes,
        short: shortHours(minutes),
        text: `${weekdayAndDate(date)}: ${hours(minutes)}`,
    }));
    return {
        key: 'hours',
        label: text.hours,
        value: hours(kpi.minutes),
        hint: text.hoursToday(kpi.days.find((day) => day.date === today)?.minutes ?? 0),
        href: '/erp/horas',
        chart: (onPoint) => <DayBars bars={bars} today={today} onPoint={onPoint} />,
        details: inWords(bars),
    };
}

function receivables({ receivables_30d: kpi }: Kpis): Tile | null {
    if (!kpi) return null;
    return {
        key: 'receivables',
        label: text.receivables,
        value: shortMoney(kpi.amount_cents),
        hint: text.receivablesHint(kpi.count, kpi.overdue_cents),
        href: '/erp/financeiro/titulos?kind=receber',
        chart: (onPoint) => (
            <ShareBar
                onPoint={onPoint}
                parts={[
                    { key: 'due', value: kpi.amount_cents, text: text.due(kpi.count), tone: 'neutral' },
                    { key: 'late', value: kpi.overdue_cents, text: text.late(kpi.overdue_cents), tone: 'danger' },
                ]}
            />
        ),
        details: text.due(kpi.count),
    };
}

const reviewsPending: Maker = ({ reviews_pending: kpi }) =>
    kpi && {
        key: 'reviews',
        label: text.reviews,
        value: String(kpi.count),
        hint: text.reviewsHint,
        href: '/erp/juridico/prazos',
        tone: kpi.count > 0 ? 'warning' : 'neutral',
    };

const stalledCases: Maker = ({ stalled_cases: kpi }) =>
    kpi && {
        key: 'stalled',
        label: text.stalled,
        value: String(kpi.count),
        hint: text.stalledHint,
        href: '/erp/juridico/processos-parados',
        tone: kpi.count > 0 ? 'warning' : 'neutral',
    };

/** The order of the board: someone without a permission gets the next indicator instead of a gap. */
const MAKERS: Maker[] = [fatalDeadlines, newPublications, hoursOfWeek, receivables, reviewsPending, stalledCases];

function KpiTile({ chart, hint, label, value, href, tone, details }: Tile) {
    const [point, setPoint] = useState<Point | null>(null);
    return (
        <Stat
            label={label}
            value={value}
            href={href}
            tone={tone}
            details={details}
            hint={<Swap value={point?.key ?? 'hint'}>{point?.text ?? hint}</Swap>}
        >
            {chart?.(setPoint)}
        </Stat>
    );
}

/** The four numbers that matter first; each one leads to the screen that explains it. */
export function KpiRow({ kpis, today }: { kpis: Kpis; today: string }) {
    const tiles = MAKERS.map((make) => make(kpis, today))
        .filter((tile) => tile !== null)
        .slice(0, SHOWN);
    if (tiles.length === 0) return null;
    return (
        <section aria-label={text.label}>
            <ul className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
                {tiles.map(({ key, ...tile }) => (
                    <li key={key}>
                        <KpiTile {...tile} key={key} />
                    </li>
                ))}
            </ul>
        </section>
    );
}
