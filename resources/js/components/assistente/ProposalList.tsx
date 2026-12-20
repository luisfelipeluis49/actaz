import { router } from '@inertiajs/react';

import { assistenteText as text } from '../../i18n/assistente';
import { draftLintText } from '../../i18n/draftLint';
import { vaultPtBR } from '../../i18n/vault';
import { Badge, Button } from '../ui';
import { DraftLintHints } from './DraftLintHints';
import { payloadText, type ProposalItem } from './session-types';

const details = text.proposals.externalImportDetails;

function DetailRow({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
    return (
        <div>
            <dt className="inline font-medium">{label} </dt>
            <dd className={mono ? 'inline font-mono' : 'inline'}>{value}</dd>
        </div>
    );
}

function LinkedRecords({ payload }: { payload: Record<string, unknown> }) {
    const hasCase = payload.legal_case_id != null;
    const hasContact = payload.contact_id != null;
    if (!hasCase && !hasContact) {
        return null;
    }
    return (
        <div>
            {hasCase && (
                <span>
                    {details.caseLabel}
                    {payloadText(payload.legal_case_id)}
                </span>
            )}
            {hasCase && hasContact && ' · '}
            {hasContact && (
                <span>
                    {details.contactLabel}
                    {payloadText(payload.contact_id)}
                </span>
            )}
        </div>
    );
}

function ExternalImportDetails({ payload }: { payload: Record<string, unknown> }) {
    const kind = payloadText(payload.kind, 'other');
    return (
        <div className="mt-2 rounded-control border border-border bg-surface px-2.5 py-2 text-xs text-foreground">
            <p className="font-medium text-foreground">{details.approvalWarning}</p>
            <dl className="mt-1 grid gap-x-4 gap-y-0.5 sm:grid-cols-2">
                <DetailRow label={details.driveLabel} value={payloadText(payload.drive_id)} mono />
                <DetailRow label={details.itemLabel} value={payloadText(payload.item_id)} mono />
                <DetailRow label={details.kindLabel} value={vaultPtBR.kindLabels[kind] ?? kind} />
                <LinkedRecords payload={payload} />
            </dl>
        </div>
    );
}

/** A save_vault_draft proposal: the draft text, verbatim, plus the advisory checklist (#219). */
function VaultDraftDetails({ proposal }: { proposal: ProposalItem }) {
    const content = typeof proposal.payload.content === 'string' ? proposal.payload.content : null;
    return (
        <div className="mt-2 space-y-2">
            {content && (
                <details className="rounded-control border border-border bg-surface text-xs">
                    <summary className="cursor-pointer rounded-control px-2.5 py-2 font-medium text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none">
                        {draftLintText.draftContentToggle}
                    </summary>
                    <div
                        data-vault-draft-content
                        className="px-2.5 pb-2 break-words whitespace-pre-wrap text-foreground"
                    >
                        {content}
                    </div>
                </details>
            )}
            <DraftLintHints hints={proposal.draft_lint_hints} />
        </div>
    );
}

function decide(sessionId: number, proposalId: number, action: 'aprovar' | 'rejeitar') {
    router.post(`/erp/juridico/agentes/${sessionId}/propostas/${proposalId}/${action}`, {}, { preserveScroll: true });
}

function ProposalCard({ sessionId, proposal }: { sessionId: number; proposal: ProposalItem }) {
    return (
        <li className="rounded-control border border-border bg-surface-subtle p-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                    <span className="font-semibold text-foreground">{proposal.title}</span>
                    <span className="ml-2 text-xs text-foreground-muted">
                        ({text.proposals.kinds[proposal.kind] ?? proposal.kind} · {proposal.agent_label})
                    </span>
                </div>
                <Badge tone="neutral">{text.proposals.status[proposal.status] ?? proposal.status}</Badge>
            </div>
            {proposal.kind === 'importar_arquivo_externo' && <ExternalImportDetails payload={proposal.payload} />}
            {proposal.kind === 'save_vault_draft' && <VaultDraftDetails proposal={proposal} />}
            {proposal.executed_record_type && proposal.executed_record_id && (
                <p className="mt-1 text-xs text-success-emphasis">
                    {text.proposals.executedRecord} {proposal.executed_record_type} #{proposal.executed_record_id}
                </p>
            )}
            {proposal.status === 'pending' && (
                <div className="mt-2 flex flex-wrap gap-2">
                    <Button size="sm" onClick={() => decide(sessionId, proposal.id, 'aprovar')}>
                        {text.proposals.approve}
                    </Button>
                    <Button size="sm" variant="secondary" onClick={() => decide(sessionId, proposal.id, 'rejeitar')}>
                        {text.proposals.reject}
                    </Button>
                </div>
            )}
        </li>
    );
}

export function ProposalList({ sessionId, proposals }: { sessionId: number; proposals: ProposalItem[] }) {
    return (
        <section className="space-y-2 border-t border-border pt-3">
            <h3 className="text-sm font-semibold text-foreground">{text.proposals.title}</h3>
            <p className="text-xs text-foreground-muted">{text.proposals.subtitle}</p>
            <ul className="space-y-2">
                {proposals.map((proposal) => (
                    <ProposalCard key={proposal.id} sessionId={sessionId} proposal={proposal} />
                ))}
            </ul>
        </section>
    );
}
