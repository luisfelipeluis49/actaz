import { router, useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { Button, Card, FormField, Textarea } from '@/components/ui';

import { formatIsoDateBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';
import { checkboxClass, PublicationPortalRowItem, RequirementPortalRowItem } from './cases/PortalRows';

export interface PortalPublicationRow {
    id: number;
    availability_date: string;
    document_type: string | null;
    portal_visible: boolean;
    portal_summary: string | null;
    portal_summary_approved_at: string | null;
}

export interface PortalDeadlineRow {
    id: number;
    title: string;
    fatal_deadline: string;
    portal_visible: boolean;
}

export interface PortalRequirementRow {
    id: number;
    label: string;
    portal_requested?: boolean;
    portal_instruction?: string | null;
    portal_due_on?: string | null;
    portal_client_message?: string | null;
}

interface Props {
    caseId: number;
    isSealed: boolean;
    canManagePortal: boolean;
    portalEnabled: boolean;
    portalStatusSummary: string | null;
    deadlines: PortalDeadlineRow[];
    publications: PortalPublicationRow[];
    requirements: PortalRequirementRow[];
}

function useCasePortalForm(caseId: number, portalEnabled: boolean, portalStatusSummary: string | null) {
    const caseForm = useForm({ portal_enabled: portalEnabled, portal_status_summary: portalStatusSummary ?? '' });
    const submitCase = (e: FormEvent) => {
        e.preventDefault();
        caseForm.put(`/erp/juridico/cases/${caseId}/portal`, { preserveScroll: true });
    };
    return { caseForm, submitCase };
}

function CasePortalForm({
    caseId,
    portalEnabled,
    portalStatusSummary,
}: Pick<Props, 'caseId' | 'portalEnabled' | 'portalStatusSummary'>) {
    const { caseForm, submitCase } = useCasePortalForm(caseId, portalEnabled, portalStatusSummary);

    return (
        <form onSubmit={submitCase} className="space-y-3">
            <label className="flex items-center gap-2 text-sm font-medium text-foreground">
                <input
                    type="checkbox"
                    checked={caseForm.data.portal_enabled}
                    onChange={(e) => caseForm.setData('portal_enabled', e.target.checked)}
                    className={checkboxClass}
                />
                {portalStrings.erp.caseEnabledLabel}
            </label>
            <FormField
                id="portal-status-summary"
                label={portalStrings.erp.caseSummaryLabel}
                error={caseForm.errors.portal_status_summary}
            >
                <Textarea
                    rows={2}
                    maxLength={1000}
                    value={caseForm.data.portal_status_summary}
                    onChange={(e) => caseForm.setData('portal_status_summary', e.target.value)}
                />
            </FormField>
            <Button type="submit" size="sm" disabled={caseForm.processing}>
                {portalStrings.erp.saveButton}
            </Button>
        </form>
    );
}

function PortalGroup({ title, children }: { title: string; children: ReactNode }) {
    return (
        <div className="space-y-2 border-t border-border pt-4">
            <h3 className="text-sm font-semibold text-foreground">{title}</h3>
            {children}
        </div>
    );
}

function DeadlineToggles({ caseId, deadlines }: { caseId: number; deadlines: PortalDeadlineRow[] }) {
    const toggleDeadline = (d: PortalDeadlineRow) => {
        router.put(
            `/erp/juridico/cases/${caseId}/prazos/${d.id}/portal`,
            { portal_visible: !d.portal_visible },
            { preserveScroll: true },
        );
    };
    return (
        <PortalGroup title="Prazos no Portal">
            <ul className="divide-y divide-border text-sm">
                {deadlines.map((d) => (
                    <li key={d.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
                        <span className="text-foreground">
                            {d.title} ({formatIsoDateBR(d.fatal_deadline)})
                        </span>
                        <Button variant="secondary" size="sm" onClick={() => toggleDeadline(d)}>
                            {d.portal_visible ? portalStrings.erp.hideFromPortal : portalStrings.erp.showInPortal}
                        </Button>
                    </li>
                ))}
            </ul>
        </PortalGroup>
    );
}

function PortalManager({ caseId, deadlines, publications, requirements, ...rest }: Props) {
    return (
        <>
            <CasePortalForm
                caseId={caseId}
                portalEnabled={rest.portalEnabled}
                portalStatusSummary={rest.portalStatusSummary}
            />
            {deadlines.length > 0 && <DeadlineToggles caseId={caseId} deadlines={deadlines} />}
            {publications.length > 0 && (
                <PortalGroup title={portalStrings.erp.movementsTitle}>
                    <ul className="space-y-3">
                        {publications.map((pub) => (
                            <PublicationPortalRowItem key={pub.id} caseId={caseId} pub={pub} />
                        ))}
                    </ul>
                </PortalGroup>
            )}
            {requirements.length > 0 && (
                <PortalGroup title="Solicitações de documentos no Portal">
                    <ul className="space-y-3">
                        {requirements.map((req) => (
                            <RequirementPortalRowItem key={req.id} caseId={caseId} req={req} />
                        ))}
                    </ul>
                </PortalGroup>
            )}
        </>
    );
}

export default function CasePortalPanel(props: Props) {
    const { isSealed, canManagePortal, portalEnabled } = props;
    return (
        <Card as="section" aria-labelledby="case-portal-heading" className="space-y-5 p-5">
            <h2 id="case-portal-heading" className="font-serif text-xl text-foreground">
                {portalStrings.erp.caseTitle}
            </h2>
            {isSealed ? (
                <p className="rounded-control border border-border bg-warning-subtle px-3 py-2 text-sm text-warning-emphasis">
                    {portalStrings.erp.caseSealedWarning}
                </p>
            ) : !canManagePortal ? (
                <p className="text-sm text-foreground-muted">
                    {portalEnabled
                        ? 'Portal habilitado para este processo.'
                        : 'Portal não habilitado para este processo.'}
                </p>
            ) : (
                <PortalManager {...props} />
            )}
        </Card>
    );
}
