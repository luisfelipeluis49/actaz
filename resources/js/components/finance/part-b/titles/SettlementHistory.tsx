import { router } from '@inertiajs/react';

import { Badge, Button, useConfirm } from '../../../ui';
import { shortDate } from '../dates';
import { staying } from '../forms/staying';
import { isZero, money } from '../money';
import type { Settlement } from '../titles-types';

/** Undoes a payment, once the person has confirmed what that means. */
export function useReversal() {
    const confirm = useConfirm();
    return async (settlement: Settlement) => {
        const agreed = await confirm({
            title: `Estornar a baixa de ${money(settlement.principal_cents)}?`,
            description: 'O valor volta a ficar em aberto e o caixa recebe o lançamento contrário, com a data de hoje.',
            confirmLabel: 'Estornar baixa',
            tone: 'danger',
        });
        if (agreed) router.post(`/erp/financeiro/baixas/${settlement.id}/estornos`, {}, staying());
    };
}

function Line({ settlement, canManage }: { settlement: Settlement; canManage: boolean }) {
    const reverse = useReversal();
    const { principal_cents: principal, acrescimo_cents: extra, desconto_cents: discount } = settlement;
    const adjustments = [
        !isZero(extra) && `acréscimo de ${money(extra)}`,
        !isZero(discount) && `desconto de ${money(discount)}`,
    ].filter(Boolean);
    return (
        <li className="flex min-h-10 flex-wrap items-center gap-x-4 gap-y-1 py-1.5 text-sm">
            <span className="w-24 text-foreground-muted tabular-nums">{shortDate(settlement.paid_on)}</span>
            <span className="font-medium tabular-nums">{money(principal)}</span>
            <span className="flex-1 text-xs text-foreground-muted tabular-nums">
                {adjustments.length ? `com ${adjustments.join(' e ')}` : 'sem acréscimo nem desconto'}
            </span>
            {settlement.reversed && <Badge>Estornada</Badge>}
            {!settlement.reversed && canManage && (
                <Button variant="ghost" size="sm" onClick={() => reverse(settlement)}>
                    Estornar
                </Button>
            )}
        </li>
    );
}

export function SettlementHistory({ settlements, canManage }: { settlements: Settlement[]; canManage: boolean }) {
    return (
        <div>
            <p className="text-xs font-medium text-foreground-muted">Histórico de baixas</p>
            <ul className="mt-1 divide-y divide-border">
                {settlements.map((settlement) => (
                    <Line key={settlement.id} settlement={settlement} canManage={canManage} />
                ))}
            </ul>
        </div>
    );
}
