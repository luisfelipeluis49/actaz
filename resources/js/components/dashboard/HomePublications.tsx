import { dayMonth, inicioText } from '../../i18n/inicio';
import { cn, Section, SectionLink } from '../ui';
import { HomeRow, QuietEmpty } from './HomeRow';
import type { HomePublication } from './types';

const text = inicioText.publications;

function UnreadMark({ isNew }: { isNew: boolean }) {
    return (
        <span className={cn('size-2 shrink-0 rounded-full', isNew && 'bg-accent')}>
            {isNew && <span className="sr-only">{text.unread}</span>}
        </span>
    );
}

function AvailableOn({ day }: { day: string }) {
    return (
        <span className="shrink-0 text-xs text-foreground-muted tabular-nums">
            <span className="sr-only">{text.available} </span>
            <time dateTime={day}>{dayMonth(day)}</time>
        </span>
    );
}

/** The top of the inbox: what the courts sent and nobody has triaged yet. */
export function HomePublications({ publications }: { publications: HomePublication[] }) {
    return (
        <Section
            title={text.title}
            actions={<SectionLink href="/erp/juridico/publicacoes">{text.all}</SectionLink>}
            className="flex-1"
        >
            {publications.length === 0 && <QuietEmpty>{text.empty}</QuietEmpty>}
            <ul className="divide-y divide-border">
                {publications.map((item) => (
                    <HomeRow
                        key={item.id}
                        href={item.href}
                        lead={<UnreadMark isNew={item.is_new} />}
                        quiet={!item.is_new}
                        title={`${item.kind ?? text.unknownKind} · ${item.court}`}
                        detail={item.case_label && <span className="tabular-nums">{item.case_label}</span>}
                        badge={<AvailableOn day={item.published_on} />}
                    />
                ))}
            </ul>
        </Section>
    );
}
