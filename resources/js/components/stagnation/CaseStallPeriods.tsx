import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Card } from '@/components/ui';

import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { stagnationAlertMessage, stagnationStrings } from '../../i18n/stagnation';
import StallPeriodsForm from './StallPeriodsForm';

/** The `stall_periods` prop built by `law::case_stall_periods::dossier_section` (#106). */
export interface StallPeriodsSection {
    enforcement_kind: string | null;
    unsuccessful_attempt_known_on: string | null;
    prescription_years: number | null;
    effective_prescription_years: number | null;
    plaintiff_pending_since: string | null;
    dates: {
        milestone: string;
        suspension_warning: string;
        suspension_end: string;
        prescription: string | null;
        prescription_years: number | null;
    } | null;
    notes: string[];
    alerts: {
        id: number;
        kind: string;
        stage: string | null;
        last_movement_on: string;
        days_without_movement: number;
        legal_date: string | null;
    }[];
    can_manage: boolean;
    today: string;
}

const t = stagnationStrings.stall;

type Dates = NonNullable<StallPeriodsSection['dates']>;

function DateTerm({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-medium tracking-wider text-foreground-muted uppercase">{label}</dt>
            <dd className="mt-1 text-sm text-foreground tabular-nums">{children}</dd>
        </div>
    );
}

function StallDates({ dates }: { dates: Dates }) {
    return (
        <dl className="mb-4 grid gap-4 sm:grid-cols-3">
            <DateTerm label={t.suspensionWarning}>{formatPlainDateBR(dates.suspension_warning)}</DateTerm>
            <DateTerm label={t.suspensionEnd}>{formatPlainDateBR(dates.suspension_end)}</DateTerm>
            <DateTerm label={t.prescription}>
                <span className="font-semibold text-danger">
                    {dates.prescription ? formatPlainDateBR(dates.prescription) : '—'}
                </span>
                {dates.prescription_years !== null && (
                    <span className="ml-1 text-foreground-muted">
                        (1 ano + {t.yearsValue(dates.prescription_years)})
                    </span>
                )}
            </DateTerm>
        </dl>
    );
}

function StallAlerts({ alerts }: { alerts: StallPeriodsSection['alerts'] }) {
    if (alerts.length === 0) return <p className="mb-4 text-sm text-foreground-muted">{t.noAlerts}</p>;
    return (
        <ul className="mb-4 space-y-2 text-sm">
            {alerts.map((alert) => (
                <li key={alert.id} className="rounded-control border border-border bg-warning-subtle px-3 py-2">
                    <span className="block text-xs font-medium text-foreground">
                        {stagnationStrings.kinds[alert.kind] ?? alert.kind}
                    </span>
                    <span className="text-warning-emphasis">
                        {alert.kind === 'threshold'
                            ? stagnationStrings.daysValue(alert.days_without_movement)
                            : stagnationAlertMessage(alert, formatPlainDateBR)}
                    </span>
                </li>
            ))}
        </ul>
    );
}

/**
 * Statutory stall periods on the case dossier (#106): CPC Arts. 485 II/III and 921, Lei 6.830/1980 Art. 40.
 * Reads the `stall_periods` page prop itself, so `Cases/Show.tsx` only needs one import and one render line.
 */
export default function CaseStallPeriods({ caseId }: { caseId: number }) {
    const section = usePage<{ stall_periods?: StallPeriodsSection }>().props.stall_periods;
    if (!section) {
        return null;
    }

    return (
        <Card as="section" aria-labelledby="case-stall-periods" className="p-6">
            <h2 id="case-stall-periods" className="mb-2 font-serif text-xl text-foreground">
                {t.title}
            </h2>
            <p className="mb-4 text-sm text-foreground-muted">{t.intro}</p>
            {section.notes.map((note) => (
                <p
                    key={note}
                    role="note"
                    className="mb-3 rounded-control border border-border bg-warning-subtle px-4 py-3 text-sm text-warning-emphasis"
                >
                    {t.notes[note] ?? note}
                </p>
            ))}
            {section.dates && <StallDates dates={section.dates} />}
            <h3 className="mb-2 text-sm font-semibold text-foreground">{t.openAlerts}</h3>
            <StallAlerts alerts={section.alerts} />
            {section.can_manage && <StallPeriodsForm caseId={caseId} section={section} />}
        </Card>
    );
}
