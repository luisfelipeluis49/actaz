import { useEffect, useState, type ReactNode } from 'react';
import { proposalText as text } from '../../i18n/proposals';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import { type Assessment, type Fee, type Finding, proposalPath } from './ProposalBase';
import type { Reference } from './ProposalFeeFields';

function AmountList({ assessment }: { assessment: Assessment }) {
    const amounts = [
        [text.estimated, assessment.contractual_cents],
        [text.success, assessment.success_cents],
        [text.combined, assessment.combined_cents],
        [text.minimum, assessment.minimum_cents],
    ] as const;
    return (
        <dl className="grid gap-2 sm:grid-cols-2">
            {amounts.map(([label, amount]) =>
                amount === null ? null : (
                    <div key={label} className="rounded-control border border-border bg-surface-subtle p-3">
                        <dt className="text-sm text-foreground-muted">{label}</dt>
                        <dd className="text-lg font-semibold text-foreground tabular-nums">
                            {formatCurrencyBRL(amount)}
                        </dd>
                    </div>
                ),
            )}
        </dl>
    );
}

function FindingItem({ finding, children }: { finding: Finding; children?: ReactNode }) {
    const block = finding.severity === 'BLOCK';
    return (
        <li
            className={
                block
                    ? 'rounded-control border border-danger bg-danger-subtle p-3 text-danger-emphasis'
                    : 'rounded-control border border-warning bg-warning-subtle p-3 text-warning-emphasis'
            }
        >
            <strong className="block text-sm">{block ? text.block : text.warn}</strong>
            <p className="text-sm">
                {finding.message} <span className="whitespace-normal">({finding.citation})</span>
            </p>
            {children}
        </li>
    );
}

export function FeeResult({
    assessment,
    children,
}: {
    assessment: Assessment;
    children?: (finding: Finding) => ReactNode;
}) {
    return (
        <>
            <AmountList assessment={assessment} />
            {assessment.findings.length ? (
                <ul className="space-y-2">
                    {assessment.findings.map((finding) => (
                        <FindingItem key={finding.code} finding={finding}>
                            {children?.(finding)}
                        </FindingItem>
                    ))}
                </ul>
            ) : (
                <p className="text-sm text-foreground-muted">{text.noFindings}</p>
            )}
        </>
    );
}

async function requestAssessment(opportunityId: number, body: string, signal: AbortSignal) {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    const response = await fetch(`${proposalPath(opportunityId)}/calculo`, {
        method: 'POST',
        headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
            'X-Requested-With': 'XMLHttpRequest',
            'X-XSRF-TOKEN': decodeURIComponent(cookie?.slice('XSRF-TOKEN='.length) ?? ''),
        },
        body,
        cache: 'no-store',
        signal,
    });
    return response.ok ? ((await response.json()) as Assessment) : null;
}

function useAssessment(opportunityId: number, request: string) {
    const [result, setResult] = useState<{ request: string; assessment: Assessment | null }>();

    useEffect(() => {
        const controller = new AbortController();
        const timer = window.setTimeout(async () => {
            try {
                const assessment = await requestAssessment(opportunityId, request, controller.signal);
                if (!controller.signal.aborted) setResult({ request, assessment });
            } catch {
                if (!controller.signal.aborted) setResult({ request, assessment: null });
            }
        }, 300);
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [request, opportunityId]);

    return result;
}

export function LiveFees({
    opportunityId,
    fee,
    service_uf,
    minimum_id,
}: Reference & { opportunityId: number; fee: Fee }) {
    const request = JSON.stringify({ terms: { fee, service_uf, minimum_id } });
    const result = useAssessment(opportunityId, request);

    return (
        <div aria-live="polite" className="space-y-3">
            {result?.request !== request ? (
                <p className="text-sm text-foreground-muted">{text.calculating}</p>
            ) : result.assessment ? (
                <FeeResult assessment={result.assessment} />
            ) : (
                <p className="text-sm font-medium text-danger">{text.calculationFailed}</p>
            )}
        </div>
    );
}
