import { router } from '@inertiajs/react';

import { formatTimestampBR } from '../../../../i18n/cases';
import { memoryPtBR as t } from '../../../../i18n/memory';
import { Badge, Button, Card } from '../../../ui';
import { type MemoryRow, scopeLabel } from './types';

function ProposalItem({ item }: { item: MemoryRow }) {
    return (
        <li className="py-4 first:pt-0 last:pb-0">
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                        <span className="font-medium text-foreground">{item.title}</span>
                        <Badge tone="warning">{scopeLabel(item.scope)}</Badge>
                    </div>
                    {item.proposed_by_agent && (
                        <p className="mt-0.5 text-xs text-foreground-muted">
                            {t.proposedBy(item.proposed_by_agent)} · {formatTimestampBR(item.created_at)}
                        </p>
                    )}
                    <p className="mt-2 text-sm whitespace-pre-wrap text-foreground">{item.content}</p>
                </div>
                {item.can_manage && (
                    <div className="flex gap-2">
                        <Button size="sm" onClick={() => router.post(`/erp/juridico/memoria/${item.id}/aprovacao`)}>
                            {t.approve}
                        </Button>
                        <Button
                            size="sm"
                            variant="secondary"
                            onClick={() => router.post(`/erp/juridico/memoria/${item.id}/rejeicao`)}
                        >
                            {t.reject}
                        </Button>
                    </div>
                )}
            </div>
        </li>
    );
}

export function MemoryProposals({ proposals }: { proposals: MemoryRow[] }) {
    return (
        <Card as="section" className="mb-8 p-5">
            <h2 className="mb-4 text-base font-semibold text-foreground">{t.proposalsTitle}</h2>
            {proposals.length === 0 ? (
                <p className="text-sm text-foreground-muted">{t.proposalsEmpty}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {proposals.map((item) => (
                        <ProposalItem key={item.id} item={item} />
                    ))}
                </ul>
            )}
        </Card>
    );
}
