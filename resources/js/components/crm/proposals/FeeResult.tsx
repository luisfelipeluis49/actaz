import { formatCurrencyBRL } from '../../../i18n/pt-BR';
import { proposalText, reviewText as text } from '../../../i18n/proposals';
import { Lively, Swap } from '../../motion';
import { cn } from '../../ui';
import { Blocks, Warnings } from './Findings';
import { blocksOf, warningsOf } from './review';
import type { Assessment, Fee, Reference } from './types';
import { feeRequest, useAssessment } from './useAssessment';

function Amount({ label, cents, main = false }: { label: string; cents: number; main?: boolean }) {
    const value = formatCurrencyBRL(cents);
    return (
        <div className={cn(main && 'w-full')}>
            <dt className="text-[0.8125rem] text-foreground-muted">{label}</dt>
            <dd className={cn('tabular-nums', main ? 'mt-1 text-2xl leading-tight font-semibold' : 'mt-0.5 text-sm')}>
                <Swap value={value}>{value}</Swap>
            </dd>
        </div>
    );
}

/** What the client would pay, then the numbers it is compared with. */
export function Amounts({ assessment }: { assessment: Assessment }) {
    const { contractual_cents: whole, success_cents: success } = assessment;
    const amounts = [
        [proposalText.estimated, whole],
        [text.success, success === whole ? null : success],
        [text.combined, assessment.combined_cents],
        [text.minimum, assessment.minimum_cents],
    ] as const;
    const known = amounts.filter(([, cents]) => cents !== null);
    if (known.length === 0) return null;
    return (
        <Lively as="dl" className="relative flex flex-wrap gap-x-8 gap-y-3">
            {known.map(([label, cents]) => (
                <Amount key={label} main={label === proposalText.estimated} label={label} cents={cents as number} />
            ))}
        </Lively>
    );
}

/** Amounts and findings of a fee that is still being decided: nothing to confirm yet. */
function FeeResult({ assessment }: { assessment: Assessment }) {
    const warnings = warningsOf(assessment);
    return (
        <div className="space-y-4">
            <Amounts assessment={assessment} />
            <Blocks findings={blocksOf(assessment)} />
            <Warnings title={text.warnings(warnings.length)} findings={warnings} />
            {assessment.findings.length === 0 && <p className="text-sm text-foreground-muted">{text.clear}</p>}
        </div>
    );
}

/** The result of the fee as it is on the screen, saved or not. */
export function LiveFees({ opportunityId, fee, reference }: { opportunityId: number; fee: Fee; reference: Reference }) {
    const { assessment, busy, failed } = useAssessment(opportunityId, feeRequest(fee, reference));
    return (
        <div aria-live="polite" aria-busy={busy || undefined} className="transition-opacity aria-busy:opacity-60">
            {assessment && <FeeResult assessment={assessment} />}
            {!assessment && (
                <p className={cn('text-sm', failed ? 'font-medium text-danger' : 'text-foreground-muted')}>
                    {failed ? text.failed : text.calculating}
                </p>
            )}
        </div>
    );
}
