import { Link } from '@inertiajs/react';
import { checklistText, funnelText as text, lossReasons, practiceAreas } from '../../i18n/crm';
import { proposalText } from '../../i18n/proposals';
import { Button } from '../ui';
import { CrmField, crmButton, crmField } from './Fields';
import { busyProps } from './focus';
import type { FunnelMove } from './useFunnelMove';

type FiltersProps = {
    members: { id: number; name: string }[];
    member: string;
    area: string;
    onMember: (value: string) => void;
    onArea: (value: string) => void;
};

/** Board filters. Each select has a visible label (audited in #133). */
export function FunnelFilters({ members, member, area, onMember, onArea }: FiltersProps) {
    return (
        <div className="grid max-w-2xl gap-3 sm:grid-cols-2" role="group" aria-label={text.filters}>
            <CrmField id="funnel-member" label={text.responsible}>
                <select
                    id="funnel-member"
                    className={crmField}
                    value={member}
                    onChange={(e) => onMember(e.target.value)}
                >
                    <option value="">{text.allMembers}</option>
                    <option value="unassigned">{text.unassigned}</option>
                    {members.map(({ id, name }) => (
                        <option key={id} value={id}>
                            {name}
                        </option>
                    ))}
                </select>
            </CrmField>
            <CrmField id="funnel-area" label={text.practiceArea}>
                <select id="funnel-area" className={crmField} value={area} onChange={(e) => onArea(e.target.value)}>
                    <option value="">{text.allAreas}</option>
                    {Object.entries(practiceAreas).map(([key, label]) => (
                        <option key={key} value={key}>
                            {label}
                        </option>
                    ))}
                </select>
            </CrmField>
        </div>
    );
}

const navLink = 'ax-focus-ring rounded-sm text-foreground underline underline-offset-2';

export function ProposalSettingsNav() {
    return (
        <nav aria-label={proposalText.title} className="flex flex-wrap gap-4 text-sm">
            <Link href="/erp/crm/propostas/modelos" className={navLink}>
                {proposalText.templates}
            </Link>
            <Link href="/erp/crm/propostas/tabela-seccional" className={navLink}>
                {proposalText.feeTable}
            </Link>
        </nav>
    );
}

export type PendingItem = { id: number; checklist: string; label: string };

export function PendingItemsAlert({ items }: { items: PendingItem[] }) {
    return (
        <div role="alert">
            {items.length > 0 && (
                <div className="rounded-card border border-warning bg-warning-subtle p-3 text-sm text-warning-emphasis">
                    <p className="font-semibold">{checklistText.winWarning}</p>
                    <ul className="list-disc pl-5 [overflow-wrap:anywhere]">
                        {items.map((item) => (
                            <li key={item.id}>
                                {item.checklist} · {item.label}
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </div>
    );
}

function LossReasonSelect({ move }: { move: FunnelMove }) {
    const { error, reason, setReason, reasonControl } = move;
    return (
        <CrmField id="funnel-loss-reason" label={text.lossReason} error={error || undefined}>
            <select
                id="funnel-loss-reason"
                ref={reasonControl}
                className={crmField}
                value={reason}
                required
                aria-invalid={Boolean(error)}
                aria-describedby={error ? 'funnel-loss-reason-error' : undefined}
                onChange={(event) => setReason(event.target.value)}
            >
                <option value="" disabled>
                    {text.selectReason}
                </option>
                {Object.entries(lossReasons).map(([value, label]) => (
                    <option key={value} value={value}>
                        {label}
                    </option>
                ))}
            </select>
        </CrmField>
    );
}

/** Native modal (opened synchronously from the move handler so focus lands on the reason select). */
export function LossDialog({ move }: { move: FunnelMove }) {
    const { lossDialog, loss, processing } = move;
    return (
        <dialog
            ref={lossDialog}
            aria-labelledby="funnel-loss-heading"
            className="m-auto w-[calc(100%-2rem)] max-w-md overscroll-contain rounded-panel border border-border bg-surface p-6 text-foreground shadow-elev-3 backdrop:overflow-hidden backdrop:overscroll-contain backdrop:bg-black/60"
            onClose={() => {
                move.setLoss(null);
                move.setError('');
            }}
        >
            <h2 id="funnel-loss-heading" className="font-serif text-2xl leading-tight text-foreground">
                {text.markLost}
            </h2>
            <p className="mt-1 text-sm text-foreground-muted [overflow-wrap:anywhere]">
                {loss?.card.title} · {loss?.card.contact_name}
            </p>
            <form onSubmit={move.submitLoss} className="mt-4 space-y-4">
                <LossReasonSelect move={move} />
                <div className="flex flex-wrap items-center gap-2">
                    <button type="submit" className={crmButton} {...busyProps(processing)}>
                        {processing ? text.moving : text.markLost}
                    </button>
                    <Button variant="ghost" onClick={() => lossDialog.current?.close()}>
                        {text.cancel}
                    </Button>
                </div>
            </form>
        </dialog>
    );
}
