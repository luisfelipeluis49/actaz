import { assistenteText as text } from '../../i18n/assistente';
import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../ui';
import type { LlmCallAudit } from './audit-types';

const COLUMNS = [
    '#',
    text.llmTierLabel,
    text.llmRequestedTierLabel,
    text.llmReasonLabel,
    text.llmFlagsLabel,
    text.llmProviderLabel,
    text.llmModelLabel,
    text.llmFinishLabel,
    text.llmTokensLabel,
    text.llmLatencyLabel,
    text.llmRequestIdLabel,
];

const cell = 'px-3 py-1.5';

function tierLabel(tier: string | null): string {
    return tier ? (text.tierLabels[tier] ?? tier) : '—';
}

function routingFlags(call: LlmCallAudit): string {
    return (
        [
            call.routing_capped ? text.routingFlags.capped : null,
            call.routing_degraded ? text.routingFlags.degraded : null,
            call.routing_escalated ? text.routingFlags.escalated : null,
            call.fallback_used ? text.routingFlags.fallback : null,
        ]
            .filter(Boolean)
            .join(', ') || '—'
    );
}

function LlmCallRow({ call }: { call: LlmCallAudit }) {
    const reason = call.routing_reason_code;
    return (
        <TableRow>
            <TableCell className={`${cell} font-medium`}>{text.roleLabels[call.role] ?? call.role}</TableCell>
            <TableCell className={cell}>{tierLabel(call.tier)}</TableCell>
            <TableCell className={cell}>{tierLabel(call.requested_tier)}</TableCell>
            <TableCell className={cell}>{reason ? (text.routingReasons[reason] ?? reason) : '—'}</TableCell>
            <TableCell className={cell}>{routingFlags(call)}</TableCell>
            <TableCell className={cell}>{call.provider ?? '—'}</TableCell>
            <TableCell className={cell}>{call.model ?? '—'}</TableCell>
            <TableCell className={cell}>{call.finish_reason ?? '—'}</TableCell>
            <TableCell className={`${cell} tabular-nums`}>{call.total_tokens ?? '—'}</TableCell>
            <TableCell className={`${cell} tabular-nums`}>
                {call.latency_ms !== null ? `${call.latency_ms} ms` : '—'}
            </TableCell>
            <TableCell className={`${cell} font-mono`}>{call.request_id ?? '—'}</TableCell>
        </TableRow>
    );
}

export function AuditLlmCalls({ calls }: { calls: LlmCallAudit[] }) {
    return (
        <Table caption={text.llmCallsTitle} captionHidden className="text-xs">
            <TableHead>
                <tr>
                    {COLUMNS.map((label) => (
                        <TableHeaderCell key={label} className="px-3 py-1.5 normal-case">
                            {label}
                        </TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {calls.map((call) => (
                    <LlmCallRow key={call.id} call={call} />
                ))}
            </TableBody>
        </Table>
    );
}
