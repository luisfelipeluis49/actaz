/** Início's props (`src/http/handlers/erp/home`). A block is `null` without its permission, or when it failed. */

/** A civil date, `yyyy-mm-dd`. */
type Day = string;

export type Today = {
    date: Day;
    period: 'manha' | 'tarde' | 'noite';
    first_name: string;
    /** 20/12 to 20/01, when procedural deadlines do not run (CPC, art. 220). */
    recess: boolean;
};

export type Kpis = {
    fatal_deadlines: {
        /** Fatal in the next seven days, today included. */
        count: number;
        overdue: number;
        next_date: Day | null;
        days: { date: Day; count: number }[];
    } | null;
    new_publications: { count: number; days: { date: Day; count: number }[] } | null;
    /** Monday to Sunday. */
    hours_week: { minutes: number; days: { date: Day; minutes: number }[] } | null;
    receivables_30d: { amount_cents: number; overdue_cents: number; count: number } | null;
    reviews_pending: { count: number } | null;
    stalled_cases: { count: number } | null;
};

export type HomeDeadline = {
    id: number;
    title: string;
    case: { id: number; label: string; is_sealed: boolean } | null;
    fatal_date: Day;
    internal_date: Day;
    /** 0 today, negative once it has passed. */
    days_left: number;
    /** `fatal` is due today; `warning` is within five business days of that court. */
    state: 'overdue' | 'fatal' | 'warning' | 'ok';
    /** Nobody answers for it, or a person who can no longer do the work. */
    needs_assignee: boolean;
    href: string;
};

export type HomePublication = {
    id: number;
    case_label: string | null;
    court: string;
    kind: string | null;
    /** The day it was made available, not the legal publication date. */
    published_on: Day;
    is_new: boolean;
    href: string;
};

export type AgendaSpan = 'hoje' | 'semana' | 'mes';

export type HomeAgendaItem = {
    /** Unique only together with `kind` and `title`. */
    id: number;
    kind: 'appointment' | 'task' | 'fatal_deadline' | 'internal_deadline' | 'hearing' | 'examination';
    title: string;
    date: Day;
    /** São Paulo time with its offset, or `null` without a time of day. Before `date` when it began on an earlier day. */
    starts_at: string | null;
    ends_at: string | null;
    location: string | null;
    case_label: string | null;
    done: boolean;
    href: string;
};
