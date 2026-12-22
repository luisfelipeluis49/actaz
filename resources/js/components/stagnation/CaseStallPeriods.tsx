import { usePage } from '@inertiajs/react';

import { type Fact, Facts, Notice, Section } from '@/components/ui';

import { formatIsoDateBR } from '../../i18n/cases';
import { stagnationAlertMessage, stagnationStrings } from '../../i18n/stagnation';
import DateRow from '../law/cases/DateRow';
import FormFromButton from '../law/cases/FormFromButton';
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

const day = (date: string | null | undefined) => date && <span className="tabular-nums">{formatIsoDateBR(date)}</span>;

/** What the lawyer told us, and the dates that come out of it. */
function facts({ dates, ...section }: StallPeriodsSection): Fact[] {
    const { enforcement_kind: kind, prescription_years, plaintiff_pending_since } = section;
    const years = dates?.prescription_years;
    return [
        { label: t.enforcementKind, value: kind && (t.enforcementKinds[kind] ?? kind) },
        { label: t.milestone, value: day(section.unsuccessful_attempt_known_on) },
        { label: t.prescriptionYears, value: prescription_years !== null && t.yearsValue(prescription_years) },
        { label: t.suspensionWarning, value: day(dates?.suspension_warning) },
        { label: t.suspensionEnd, value: day(dates?.suspension_end) },
        {
            label: t.prescription,
            value: dates?.prescription && (
                <>
                    <strong className="font-semibold text-danger">{day(dates.prescription)}</strong>
                    {years && <span className="text-foreground-muted"> (1 ano + {t.yearsValue(years)})</span>}
                </>
            ),
        },
        { label: t.pendingSince, value: day(plaintiff_pending_since) },
    ];
}

function AlertItem({ alert }: { alert: StallPeriodsSection['alerts'][number] }) {
    const { kind, legal_date, days_without_movement } = alert;
    const message = kind === 'threshold' ? '' : stagnationAlertMessage(alert, formatIsoDateBR);
    return (
        <DateRow
            date={legal_date}
            tone="warning"
            title={stagnationStrings.kinds[kind] ?? kind}
            detail={message || `Sem movimentação há ${stagnationStrings.daysValue(days_without_movement)}`}
        />
    );
}

function Alerts({ alerts }: { alerts: StallPeriodsSection['alerts'] }) {
    if (alerts.length === 0) return null;
    return (
        <div>
            <h3 className="text-[0.8125rem] font-semibold text-foreground">{t.openAlerts}</h3>
            <ul className="divide-y divide-border">
                {alerts.map((alert) => (
                    <AlertItem key={alert.id} alert={alert} />
                ))}
            </ul>
        </div>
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
    const known = facts(section).filter(({ value }) => Boolean(value));
    const defined = section.enforcement_kind !== null || section.plaintiff_pending_since !== null;
    const standing = section.alerts.length === 0 && t.noAlerts;
    return (
        <Section id="case-stall-periods" title={t.title} description={t.intro}>
            <div className="space-y-5">
                {section.notes.map((note) => (
                    <Notice key={note} tone="warning" role="note">
                        {t.notes[note] ?? note}
                    </Notice>
                ))}
                <Alerts alerts={section.alerts} />
                {known.length > 0 && <Facts items={known} columns={2} />}
                {section.can_manage ? (
                    <FormFromButton
                        button={defined ? t.change : t.define}
                        form={(close) => <StallPeriodsForm caseId={caseId} section={section} onDone={close} />}
                    >
                        {standing}
                    </FormFromButton>
                ) : (
                    standing && <p className="text-sm text-foreground-muted">{standing}</p>
                )}
                <p className="text-xs text-foreground-muted">{t.rule}</p>
            </div>
        </Section>
    );
}
