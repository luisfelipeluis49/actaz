import { scheduleText } from '../../../i18n/relatorios';

/** One recipient of a schedule (src/services/reports/schedules/queries.rs `RecipientView`). */
export interface ScheduleRecipient {
    user_id: number;
    name: string;
    unsubscribed_at: string | null;
}

/** One past execution (`RunView`). `run_for_date` is a civil date, `YYYY-MM-DD`. */
export interface ScheduleRun {
    id: number;
    run_for_date: string;
    status: string;
    recipients_enqueued: number;
    recipients_skipped: number;
    last_error: string | null;
    created_at: string;
}

/** `ScheduledReportView` as serialized by `GET /erp/relatorios`. */
export interface ScheduledReport {
    id: number;
    name: string;
    report_tab: string;
    frequency: string;
    day_of_week: number | null;
    day_of_month: number | null;
    period_months: number;
    responsible_user_id: number | null;
    paused_at: string | null;
    last_run_at: string | null;
    next_run_at: string;
    last_error: string | null;
    recipients: ScheduleRecipient[];
    is_current_user_recipient: boolean;
    current_user_unsubscribed: boolean;
    recent_runs: ScheduleRun[];
}

/** `OutboxFailureRow` (src/services/mail_outbox). */
export interface ScheduleOutboxFailure {
    id: number;
    category: string;
    status: string;
    attempts: number;
    max_attempts: number;
    last_error: string | null;
    updated_at: string;
}

export interface Member {
    id: number;
    name: string;
}

export const SCHEDULES_PATH = '/erp/relatorios/agendamentos';
export const FREQUENCIES = ['daily', 'weekly', 'monthly'] as const;
const RESPONSIBLE_TABS = ['kpis', 'tarefas', 'exito'];

export const scheduleUrl = (id: number, action?: string) =>
    action ? `${SCHEDULES_PATH}/${id}/${action}` : `${SCHEDULES_PATH}/${id}`;

/** Extra permission each tab needs on top of `relatorios.ver` (src/models/scheduled_report.rs). */
const TAB_PERMISSIONS: Record<string, string> = { financeiro: 'finance.view', exito: 'jurimetria.ver' };

/** Whether a member with these permission keys may schedule or manage this report tab. */
export function canUseTab(tab: string, permissions: readonly string[]): boolean {
    const needed = TAB_PERMISSIONS[tab];
    return needed === undefined || permissions.includes(needed);
}

/** Whether the report tab accepts a responsible-member filter. */
export function usesResponsible(tab: string): boolean {
    return RESPONSIBLE_TABS.includes(tab);
}

/** "Diário às 07:30", "Semanal · Segunda-feira às 07:30", "Mensal · dia 5 às 07:30". */
export function cadenceSummary(schedule: Pick<ScheduledReport, 'frequency' | 'day_of_week' | 'day_of_month'>): string {
    const at = `às ${scheduleText.deliveryTime}`;
    const label = scheduleText.frequencies[schedule.frequency] ?? schedule.frequency;
    if (schedule.frequency === 'weekly' && schedule.day_of_week !== null) {
        return `${label} · ${scheduleText.weekdays[schedule.day_of_week] ?? '—'} ${at}`;
    }
    if (schedule.frequency === 'monthly' && schedule.day_of_month !== null) {
        return `${label} · dia ${schedule.day_of_month} ${at}`;
    }
    return `${label} ${at}`;
}

/** "Últimos 12 meses" / "Último mês". */
export function periodSummary(months: number): string {
    return months === 1 ? 'Último mês' : `Últimos ${months} meses`;
}

/** Civil date `YYYY-MM-DD` → `dd/MM/yyyy`, without a Date object (which would shift it by the time zone). */
export function formatCivilDate(value: string | null | undefined): string {
    const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value ?? '');
    return match ? `${match[3]}/${match[2]}/${match[1]}` : '—';
}

export function runStatus(status: string) {
    return scheduleText.runStatuses[status] ?? { label: status, tone: 'neutral' as const };
}

/** Form state: text inputs hold strings; the payload builder turns them into numbers or null. */
export interface ScheduleFormData {
    name: string;
    report_tab: string;
    frequency: string;
    day_of_week: string;
    day_of_month: string;
    period_months: string;
    responsible_user_id: string;
    recipient_user_ids: number[];
}

/** Exactly the fields of `ScheduleInput` (report_schedules.rs), with Rust-compatible types. */
export interface SchedulePayload {
    name: string;
    report_tab: string;
    frequency: string;
    day_of_week: number | null;
    day_of_month: number | null;
    period_months: number;
    responsible_user_id: number | null;
    recipient_user_ids: number[];
}

const toNumberOrNull = (value: string): number | null => {
    if (value.trim() === '') return null;
    const parsed = Number(value);
    return Number.isInteger(parsed) ? parsed : null;
};

export function toPayload(data: ScheduleFormData): SchedulePayload {
    return {
        name: data.name.trim(),
        report_tab: data.report_tab,
        frequency: data.frequency,
        day_of_week: data.frequency === 'weekly' ? toNumberOrNull(data.day_of_week) : null,
        day_of_month: data.frequency === 'monthly' ? toNumberOrNull(data.day_of_month) : null,
        period_months: toNumberOrNull(data.period_months) ?? 0,
        responsible_user_id: usesResponsible(data.report_tab) ? toNumberOrNull(data.responsible_user_id) : null,
        recipient_user_ids: data.recipient_user_ids.map(Number),
    };
}

const inRange = (value: number | null, min: number, max: number) => value !== null && value >= min && value <= max;

/** Client-side checks mirroring the server; the server stays the source of truth. */
export function validateSchedule(payload: SchedulePayload): Partial<Record<keyof SchedulePayload, string>> {
    const errors: Partial<Record<keyof SchedulePayload, string>> = {};
    if (payload.name === '') errors.name = scheduleText.errors.name;
    if (payload.report_tab === '') errors.report_tab = scheduleText.errors.reportTab;
    if (!(FREQUENCIES as readonly string[]).includes(payload.frequency)) {
        errors.frequency = scheduleText.errors.frequency;
    }
    if (payload.frequency === 'weekly' && !inRange(payload.day_of_week, 0, 6)) {
        errors.day_of_week = scheduleText.errors.dayOfWeek;
    }
    if (payload.frequency === 'monthly' && !inRange(payload.day_of_month, 1, 28)) {
        errors.day_of_month = scheduleText.errors.dayOfMonth;
    }
    if (!inRange(payload.period_months, 1, 36)) errors.period_months = scheduleText.errors.periodMonths;
    if (payload.recipient_user_ids.length === 0) errors.recipient_user_ids = scheduleText.errors.recipients;
    return errors;
}

const optionalString = (value: number | null) => (value === null ? '' : String(value));

/** Initial form state: blank for a new schedule, prefilled for an edit (recipients limited to current members). */
export function initialFormData(schedule: ScheduledReport | null, tabs: string[], members: Member[]): ScheduleFormData {
    if (!schedule) {
        return {
            name: '',
            report_tab: tabs[0] ?? '',
            frequency: 'weekly',
            day_of_week: '1',
            day_of_month: '1',
            period_months: '12',
            responsible_user_id: '',
            recipient_user_ids: [],
        };
    }
    const memberIds = new Set(members.map((member) => member.id));
    return {
        name: schedule.name,
        report_tab: schedule.report_tab,
        frequency: schedule.frequency,
        day_of_week: optionalString(schedule.day_of_week ?? 1),
        day_of_month: optionalString(schedule.day_of_month ?? 1),
        period_months: String(schedule.period_months),
        responsible_user_id: optionalString(schedule.responsible_user_id),
        recipient_user_ids: schedule.recipients.map((r) => r.user_id).filter((id) => memberIds.has(id)),
    };
}
