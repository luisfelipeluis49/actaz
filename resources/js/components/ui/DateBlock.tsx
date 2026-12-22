import { cn } from './cn';

const MONTHS = ['jan', 'fev', 'mar', 'abr', 'mai', 'jun', 'jul', 'ago', 'set', 'out', 'nov', 'dez'];

const TONES = {
    neutral: 'bg-surface-subtle text-foreground',
    warning: 'bg-warning-subtle text-warning-emphasis',
    danger: 'bg-danger-subtle text-danger-emphasis',
};

/** Day over month, at the start of a row that is about a date: a deadline, a hearing, a due date. */
export function DateBlock({
    date,
    tone = 'neutral',
    className,
}: {
    /** `yyyy-mm-dd`, or a timestamp that starts with it. */
    date: string;
    tone?: keyof typeof TONES;
    className?: string;
}) {
    const [, month, day] = date.slice(0, 10).split('-').map(Number);
    return (
        <time
            dateTime={date.slice(0, 10)}
            className={cn('grid w-11 shrink-0 justify-items-center rounded-control py-1.5', TONES[tone], className)}
        >
            <span className="text-[1.0625rem] leading-none font-semibold tabular-nums">{day}</span>{' '}
            <span className="mt-1 text-[0.6875rem] leading-none">{MONTHS[month - 1]}</span>
        </time>
    );
}
