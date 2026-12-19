import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Button, Input, Textarea } from '@/components/ui';

import { formatIsoDateBR } from '../../../i18n/cases';
import { portalStrings } from '../../../i18n/portal';
import type { PortalPublicationRow, PortalRequirementRow } from '../CasePortalPanel';

/** Native checkbox in the token palette. */
export const checkboxClass = 'ax-focus-ring size-4 rounded border-border-strong accent-primary';

const itemClass = 'space-y-2 rounded-control border border-border bg-surface p-3 text-xs';
const compactControl = 'h-auto! px-2.5! py-1.5! text-xs!';

function usePublicationPortal(caseId: number, pub: PortalPublicationRow) {
    const [visible, setVisible] = useState(pub.portal_visible);
    const [summary, setSummary] = useState(pub.portal_summary ?? '');
    const [saving, setSaving] = useState(false);
    const save = (e: FormEvent) => {
        e.preventDefault();
        setSaving(true);
        router.put(
            `/erp/juridico/cases/${caseId}/publicacoes/${pub.id}/portal`,
            { portal_visible: visible, portal_summary: summary },
            { preserveScroll: true, onFinish: () => setSaving(false) },
        );
    };
    return { visible, setVisible, summary, setSummary, saving, save };
}

/** Visibility and client-facing summary of one publication on the client portal. */
export function PublicationPortalRowItem({ caseId, pub }: { caseId: number; pub: PortalPublicationRow }) {
    const { visible, setVisible, summary, setSummary, saving, save } = usePublicationPortal(caseId, pub);

    return (
        <li className={itemClass}>
            <div className="font-medium text-foreground tabular-nums">
                {formatIsoDateBR(pub.availability_date)}
                {pub.document_type ? ` · ${pub.document_type}` : ''}
            </div>
            <form onSubmit={save} className="space-y-2">
                <label className="flex items-center gap-2 text-foreground">
                    <input
                        type="checkbox"
                        checked={visible}
                        onChange={(e) => setVisible(e.target.checked)}
                        className={checkboxClass}
                    />
                    {portalStrings.erp.showInPortal}
                </label>
                <Textarea
                    rows={2}
                    maxLength={2000}
                    value={summary}
                    onChange={(e) => setSummary(e.target.value)}
                    placeholder={portalStrings.erp.movementSummaryPlaceholder}
                    className={`min-h-0! ${compactControl}`}
                />
                <Button type="submit" variant="secondary" size="sm" disabled={saving}>
                    {portalStrings.erp.saveMovement}
                </Button>
            </form>
        </li>
    );
}

function useRequirementPortal(caseId: number, req: PortalRequirementRow) {
    const [requested, setRequested] = useState(Boolean(req.portal_requested));
    const [instruction, setInstruction] = useState(req.portal_instruction ?? '');
    const [dueOn, setDueOn] = useState(req.portal_due_on ?? '');
    const [clientMessage, setClientMessage] = useState(req.portal_client_message ?? '');
    const [saving, setSaving] = useState(false);

    const save = (e: FormEvent) => {
        e.preventDefault();
        setSaving(true);
        router.put(
            `/erp/juridico/processos/${caseId}/documentos-exigidos/${req.id}/portal`,
            {
                portal_requested: requested,
                portal_instruction: instruction || null,
                portal_due_on: dueOn || null,
                portal_client_message: clientMessage || null,
            },
            { preserveScroll: true, onFinish: () => setSaving(false) },
        );
    };
    const values = { requested, instruction, dueOn, clientMessage, saving };
    return { values, set: { setRequested, setInstruction, setDueOn, setClientMessage }, save };
}

type RequirementPortal = ReturnType<typeof useRequirementPortal>;

function DueAndMessage({ values: v, set }: Pick<RequirementPortal, 'values' | 'set'>) {
    return (
        <div className="flex flex-wrap gap-2">
            <Input
                type="date"
                aria-label={portalStrings.erp.dueOnLabel}
                value={v.dueOn}
                onChange={(e) => set.setDueOn(e.target.value)}
                className={`w-auto! ${compactControl}`}
            />
            <Input
                maxLength={1000}
                value={v.clientMessage}
                onChange={(e) => set.setClientMessage(e.target.value)}
                placeholder={portalStrings.erp.clientMessagePlaceholder}
                className={`w-auto! min-w-[240px] flex-1 ${compactControl}`}
            />
        </div>
    );
}

/** Asks the client, through the portal, for one required document (#29). */
export function RequirementPortalRowItem({ caseId, req }: { caseId: number; req: PortalRequirementRow }) {
    const { values: v, set, save } = useRequirementPortal(caseId, req);

    return (
        <li className={itemClass}>
            <div className="font-medium text-foreground">{req.label}</div>
            <form onSubmit={save} className="space-y-2">
                <label className="flex items-center gap-2 text-foreground">
                    <input
                        type="checkbox"
                        checked={v.requested}
                        onChange={(e) => set.setRequested(e.target.checked)}
                        className={checkboxClass}
                    />
                    {portalStrings.erp.requestFromClient}
                </label>
                <Input
                    maxLength={1000}
                    value={v.instruction}
                    onChange={(e) => set.setInstruction(e.target.value)}
                    placeholder={portalStrings.erp.instructionPlaceholder}
                    className={compactControl}
                />
                <DueAndMessage values={v} set={set} />
                <Button type="submit" variant="secondary" size="sm" disabled={v.saving}>
                    {portalStrings.erp.saveRequest}
                </Button>
            </form>
        </li>
    );
}
