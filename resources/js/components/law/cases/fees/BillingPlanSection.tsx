import { Facts, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { formatFinanceCents as money } from '../../../../i18n/finance-money';
import FormFromButton from '../FormFromButton';
import { type BillingPlan, chargedOfFixed, type MissingFee, monthPt } from './billing-plan';
import BillingPlanForm from './BillingPlanForm';
import { isFixed, PreviousFeeForm } from './PreviousFee';
import { type Agreement, datePt } from './types';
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

type Instalment = BillingPlan['instalments'][number];

/** Whether something charges it, and what is left when that is only a part. */
function instalmentState({ hold, amount_cents: price, rest_cents: rest }: Instalment) {
    if (hold === 'desistida') return text.givenUp;
    if (BigInt(rest) === 0n) return text.billed;
    if (rest !== price) return text.openRest(money(rest));
    return hold === 'anterior' ? text.openEarlier : text.open;
}

function InstalmentTable({ plan }: { plan: BillingPlan }) {
    if (plan.instalments.length === 0) return null;
    return (
        <Table caption={text.instalments} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{text.instalment}</TableHeaderCell>
                    <TableHeaderCell>{text.dueOn}</TableHeaderCell>
                    <TableHeaderCell>{text.amount}</TableHeaderCell>
                    <TableHeaderCell>{text.state}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {plan.instalments.map((part) => (
                    <TableRow key={part.id}>
                        <TableCell className="tabular-nums">{text.instalmentNumber(part)}</TableCell>
                        <TableCell className="tabular-nums">{datePt(part.due_on)}</TableCell>
                        <TableCell className="tabular-nums">{money(part.amount_cents)}</TableCell>
                        <TableCell>{instalmentState(part)}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

/** Shown in a way of their own. */
type ApartFee = 'sem_resposta' | 'fixo_ja_cobrado';

const warnings: Record<Exclude<MissingFee, ApartFee>, (plan: BillingPlan) => string> = {
    sem_cobranca: () => text.noPlan,
    cobranca_diferente: (plan) => text.different(money(plan.left_cents ?? '0')),
    fora_do_periodo: () => text.outOfPeriod,
    parcelas_substituidas: () => text.replaced,
    fixo_sem_cobranca: () => text.neverPlanned,
    abatimento_desfeito: () => text.undone,
};

const isApart = (missing: MissingFee): missing is ApartFee =>
    missing === 'sem_resposta' || missing === 'fixo_ja_cobrado';

/** More was charged of a fixed fee than its price, or a new price has nothing left to charge. */
function AbovePrice({ plan }: { plan: BillingPlan }) {
    const said = ({ amount_cents: above, client }: BillingPlan['above_price'][number]) =>
        BigInt(above) > 0n ? text.abovePrice(money(above), client) : text.usedUp(client);
    return plan.above_price.map((fee) => (
        <WarningNote key={fee.version}>
            {said(fee)} {fee.client === null ? text.furtherFee : text.furtherFeeOfOther} {text.wrongCharge}
            {plan.missing.includes('fixo_ja_cobrado') && ` ${text.leaveAsIs}`}
        </WarningNote>
    ));
}

type SectionProps = { caseId: number; plan: BillingPlan; agreements: Agreement[]; canManage: boolean };

/** What stops the fee from being billed, or that an earlier agreement is still being billed. */
function PlanWarnings({ caseId, plan, agreements, canManage }: SectionProps) {
    const unanswered = agreements.find(({ version }) => version === plan.unanswered_version);
    const before = agreements.filter(({ version }) => version < (plan.unanswered_version ?? 0));
    const earlier = plan.monthly_cents === null && plan.fixed_cents === null;
    return (
        <>
            {plan.missing.map(
                (missing) => !isApart(missing) && <WarningNote key={missing}>{warnings[missing](plan)}</WarningNote>,
            )}
            {unanswered ? (
                <PreviousFeeForm
                    caseId={caseId}
                    agreement={unanswered}
                    canManage={canManage}
                    bothFixed={isFixed(unanswered.fee_kind) && before.some(({ fee_kind: kind }) => isFixed(kind))}
                    charged={chargedOfFixed(plan)}
                    standing={plan.earlier_fees}
                />
            ) : (
                <AbovePrice plan={plan} />
            )}
            {earlier && <p className="text-sm text-foreground-muted">{text.otherKind}</p>}
            {plan.closed_in && plan.bills_months && (
                <p className="text-sm text-foreground-muted">{text.closedIn(monthPt(plan.closed_in))}</p>
            )}
        </>
    );
}

function AgreedAmount({ plan }: { plan: BillingPlan }) {
    const amounts = [
        plan.monthly_cents && text.monthly(money(plan.monthly_cents)),
        plan.fixed_cents && text.fixed(money(plan.fixed_cents), plan.fixed_client),
    ];
    return amounts.filter(Boolean).join(' · ') || null;
}

/** When the agreed fee of the case is billed: the months of a retainer, or the instalments of a fixed fee. */
export default function BillingPlanSection(props: SectionProps) {
    const { caseId, plan, canManage } = props;
    return (
        <FeeSection id="case-fee-plan" title={text.planTitle} intro={text.planIntro}>
            <div className="grid gap-4">
                <PlanWarnings {...props} />
                {plan.bills_months && <MonthFacts plan={plan} />}
                {plan.bills_instalments && <InstalmentTable plan={plan} />}
                {BigInt(plan.charged_before_cents) > 0n && (
                    <p className="text-sm tabular-nums">
                        {text.chargedOutside}: {money(plan.charged_before_cents)}
                    </p>
                )}
                {BigInt(plan.given_up_cents) > 0n && (
                    <p className="text-sm tabular-nums">
                        {text.givenUpTotal}: {money(plan.given_up_cents)}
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
