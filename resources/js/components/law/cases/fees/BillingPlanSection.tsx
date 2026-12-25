import { Facts, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { formatFinanceCents as money } from '../../../../i18n/finance-money';
import FormFromButton from '../FormFromButton';
import { type BillingPlan, billsInstalments, billsMonths, monthPt } from './billing-plan';
import BillingPlanForm from './BillingPlanForm';
import { datePt } from './types';
import { FeeSection, WarningNote } from './ui';

const optionalMonth = (month: string | null) => (month ? monthPt(month) : null);

function MonthFacts({ plan }: { plan: BillingPlan }) {
    if (!plan.first_month) return null;
    const pauses = plan.pauses.map((pause) => text.pause(monthPt(pause.from_month), optionalMonth(pause.to_month)));
    const items = [
        { label: text.period, value: text.periodFrom(monthPt(plan.first_month), optionalMonth(plan.last_month)) },
        { label: text.pauses, value: pauses.join('; ') || text.noPauses },
        { label: text.billedMonths, value: plan.billed_months.map(monthPt).join(', ') || text.noneBilled },
    ];
    return <Facts items={items} />;
}

function InstalmentTable({ plan }: { plan: BillingPlan }) {
    if (plan.instalments.length === 0) return null;
    return (
        <Table caption={text.instalments} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{text.dueOn}</TableHeaderCell>
                    <TableHeaderCell>{text.amount}</TableHeaderCell>
                    <TableHeaderCell>{text.state}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {plan.instalments.map((part) => (
                    <TableRow key={part.id}>
                        <TableCell className="tabular-nums">{datePt(part.due_on)}</TableCell>
                        <TableCell className="tabular-nums">{money(part.amount_cents)}</TableCell>
                        <TableCell>{part.billed ? text.billed : text.open}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

/** What stops the fee from being billed, or that an earlier agreement is still being billed. */
function PlanWarning({ plan }: { plan: BillingPlan }) {
    if (plan.missing === 'sem_cobranca') return <WarningNote>{text.noPlan}</WarningNote>;
    if (plan.missing) return <WarningNote>{text.different(money(plan.left_cents ?? '0'))}</WarningNote>;
    const ownKind = plan.kind === 'contratual_mensal' || plan.kind === 'contratual_fixo';
    return ownKind ? null : <p className="text-sm text-foreground-muted">{text.otherKind}</p>;
}

function AgreedAmount({ plan }: { plan: BillingPlan }) {
    if (plan.kind === 'contratual_mensal') return text.monthly(money(plan.amount_cents ?? '0'));
    if (plan.kind === 'contratual_fixo') return text.fixed(money(plan.amount_cents ?? '0'));
    return null;
}

type SectionProps = { caseId: number; plan: BillingPlan; canManage: boolean };

/** When the agreed fee of the case is billed: the months of a retainer, or the instalments of a fixed fee. */
export default function BillingPlanSection({ caseId, plan, canManage }: SectionProps) {
    const outside = BigInt(plan.charged_before_cents) + BigInt(plan.event_cents);
    return (
        <FeeSection id="case-fee-plan" title={text.planTitle} intro={text.planIntro}>
            <div className="grid gap-4">
                <PlanWarning plan={plan} />
                {billsMonths(plan) && <MonthFacts plan={plan} />}
                {billsInstalments(plan) && <InstalmentTable plan={plan} />}
                {outside > 0n && (
                    <p className="text-sm tabular-nums">
                        {text.chargedOutside}: {money(outside.toString())}
                    </p>
                )}
                {canManage ? (
                    <FormFromButton
                        button={plan.revision === 0 ? text.define : text.change}
                        form={(close) => <BillingPlanForm caseId={caseId} plan={plan} close={close} />}
                    >
                        <AgreedAmount plan={plan} />
                    </FormFromButton>
                ) : (
                    <p className="text-sm text-foreground-muted">
                        <AgreedAmount plan={plan} />
                    </p>
                )}
            </div>
        </FeeSection>
    );
}
