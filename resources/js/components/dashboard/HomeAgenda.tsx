import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import { inicioText, weekdayAndDate } from '../../i18n/inicio';
import { Lively, SmoothHeight, Swap } from '../motion';
import { cn, Section, SectionLink, Segmented } from '../ui';
import { QuietEmpty } from './HomeRow';
import type { AgendaSpan, HomeAgendaItem } from './types';

const text = inicioText.agenda;
/** Three rows of three; the agenda has the rest. */
const SHOWN = 9;

const LOOKS: Record<HomeAgendaItem['kind'], string> = {
    hearing: 'bg-info-subtle text-info-emphasis',
    examination: 'bg-info-subtle text-info-emphasis',
    appointment: 'bg-success-subtle text-success-emphasis',
    task: 'bg-neutral-subtle text-neutral-emphasis',
    fatal_deadline: 'bg-danger-subtle text-danger-emphasis',
    internal_deadline: 'bg-warning-subtle text-warning-emphasis',
};

function DoneMark() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="mr-1 inline size-3.5 align-[-0.15em]"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.6"
        >
            <path d="m5 12.5 4.5 4.5L19 7.5" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
    );
}

/** "09:30", or "até 13:00" for what began before the day it is listed under. */
function clock({ date, starts_at, ends_at }: HomeAgendaItem): string | undefined {
    if (!starts_at) return undefined;
    if (starts_at.slice(0, 10) >= date) return starts_at.slice(11, 16);
    return ends_at?.startsWith(date) ? text.until(ends_at.slice(11, 16)) : undefined;
}

/** The time, with the day in front when the list has more than one. */
const when = (item: HomeAgendaItem, span: AgendaSpan) =>
    [span === 'hoje' ? '' : weekdayAndDate(item.date), clock(item)].filter(Boolean).join(' · ');

function AgendaTile({ item, span }: { item: HomeAgendaItem; span: AgendaSpan }) {
    const time = when(item, span);
    const about = [text.kinds[item.kind], item.location, item.case_label].filter(Boolean).join(' · ');
    return (
        <li
            className={cn(
                'relative rounded-xl px-4 py-3 text-[0.8125rem] transition duration-200 hover:-translate-y-0.5 hover:shadow-elev-1',
                item.done ? 'bg-surface-subtle text-foreground-muted' : LOOKS[item.kind],
            )}
        >
            <Link
                href={item.href}
                className="ax-focus-ring rounded-control font-semibold tabular-nums after:absolute after:inset-0"
            >
                {item.done && <DoneMark />}
                {time && `${time} · `}
                {item.title}
                {item.done && <span className="sr-only"> ({text.done})</span>}
            </Link>
            {about && <p className="mt-0.5 line-clamp-2 wrap-anywhere text-foreground-muted">{about}</p>}
        </li>
    );
}

/**
 * The choice shows at once; the items follow in the same list, each one where it belongs. If they do not
 * come, the choice goes back to what is on the screen.
 */
function useSpan(current: AgendaSpan) {
    const [pending, setPending] = useState<AgendaSpan | null>(null);
    const choose = (next: AgendaSpan) => {
        setPending(next);
        router.get('/erp', next === 'hoje' ? {} : { agenda: next }, {
            only: ['agenda', 'agenda_span', 'agenda_until'],
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onFinish: ({ interrupted }) => {
                if (!interrupted) setPending(null);
            },
        });
    };
    return [pending ?? current, choose] as const;
}

/** The same items in the agenda: the person's own, of every area, on the same days. */
const inTheAgenda = (from: string, to: string) =>
    `/erp/juridico/agenda?area=all&assignee=me&view=list&from=${from}&to=${to}`;

const OPTIONS = (Object.keys(text.spans) as AgendaSpan[]).map((value) => ({ value, label: text.spans[value].label }));

type HomeAgendaProps = { items: HomeAgendaItem[]; span: AgendaSpan; from: string; until: string };

/** The person's own agenda: today, or the week or month from today. */
export function HomeAgenda({ items, span, from, until }: HomeAgendaProps) {
    const [chosen, choose] = useSpan(span);
    const rest = items.length - SHOWN;
    const all = inTheAgenda(from, until);
    return (
        <Section
            title={<Swap value={span}>{text.spans[span].title}</Swap>}
            actions={
                <>
                    <Segmented label={text.spanLabel} value={chosen} options={OPTIONS} onChange={choose} />
                    <SectionLink href={all}>{text.all}</SectionLink>
                </>
            }
        >
            <SmoothHeight>
                {items.length === 0 && <QuietEmpty>{text.spans[span].empty}</QuietEmpty>}
                <Lively className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                    {items.slice(0, SHOWN).map((item) => (
                        <AgendaTile key={`${item.kind}-${item.id}-${item.title}`} item={item} span={span} />
                    ))}
                </Lively>
                {rest > 0 && (
                    <p className="mt-3 text-center">
                        <SectionLink href={all}>{text.more(rest)}</SectionLink>
                    </p>
                )}
            </SmoothHeight>
        </Section>
    );
}
