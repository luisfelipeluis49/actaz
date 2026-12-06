import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import { formatIsoDateBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';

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

export default function CasePortalPanel({
    caseId,
    isSealed,
    canManagePortal,
    portalEnabled,
    portalStatusSummary,
    deadlines,
    publications,
    requirements,
}: Props) {
    const caseForm = useForm({
        portal_enabled: portalEnabled,
        portal_status_summary: portalStatusSummary ?? '',
    });

    const submitCase = (e: FormEvent) => {
        e.preventDefault();
        caseForm.put(`/erp/juridico/cases/${caseId}/portal`, {
            preserveScroll: true,
        });
    };

    const toggleDeadline = (d: PortalDeadlineRow) => {
        router.put(
            `/erp/juridico/cases/${caseId}/prazos/${d.id}/portal`,
            { portal_visible: !d.portal_visible },
            { preserveScroll: true },
        );
    };

    return (
        <section
            aria-labelledby="case-portal-heading"
            className="rounded-lg border border-slate-200 bg-white p-5 space-y-5"
        >
            <h2 id="case-portal-heading" className="text-base font-semibold text-slate-900">
                {portalStrings.erp.caseTitle}
            </h2>

            {isSealed ? (
                <p className="rounded-md border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
                    {portalStrings.erp.caseSealedWarning}
                </p>
            ) : !canManagePortal ? (
                <p className="text-sm text-slate-600">
                    {portalEnabled
                        ? 'Portal habilitado para este processo.'
                        : 'Portal não habilitado para este processo.'}
                </p>
            ) : (
                <>
                    <form onSubmit={submitCase} className="space-y-3">
                        <label className="flex items-center gap-2 text-sm font-medium text-slate-800">
                            <input
                                type="checkbox"
                                checked={caseForm.data.portal_enabled}
                                onChange={(e) => caseForm.setData('portal_enabled', e.target.checked)}
                                className="h-4 w-4 rounded border-slate-300 text-slate-900"
                            />
                            {portalStrings.erp.caseEnabledLabel}
                        </label>

                        <div>
                            <label htmlFor="portal-status-summary" className="block text-xs font-medium text-slate-700">
                                {portalStrings.erp.caseSummaryLabel}
                            </label>
                            <textarea
                                id="portal-status-summary"
                                rows={2}
                                maxLength={1000}
                                value={caseForm.data.portal_status_summary}
                                onChange={(e) => caseForm.setData('portal_status_summary', e.target.value)}
                                className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-2 text-sm text-slate-900"
                            />
                            {caseForm.errors.portal_status_summary && (
                                <p className="mt-1 text-xs text-red-700">{caseForm.errors.portal_status_summary}</p>
                            )}
                        </div>

                        <button
                            type="submit"
                            disabled={caseForm.processing}
                            className="rounded-md bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
                        >
                            {portalStrings.erp.saveButton}
                        </button>
                    </form>

                    {deadlines.length > 0 && (
                        <div className="border-t border-slate-200 pt-4 space-y-2">
                            <h3 className="text-sm font-semibold text-slate-800">Prazos no Portal</h3>
                            <ul className="divide-y divide-slate-100 text-sm">
                                {deadlines.map((d) => (
                                    <li key={d.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
                                        <span>
                                            {d.title} ({formatIsoDateBR(d.fatal_deadline)})
                                        </span>
                                        <button
                                            type="button"
                                            onClick={() => toggleDeadline(d)}
                                            className="rounded-md border border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-800 hover:bg-slate-50"
                                        >
                                            {d.portal_visible
                                                ? portalStrings.erp.hideFromPortal
                                                : portalStrings.erp.showInPortal}
                                        </button>
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}

                    {publications.length > 0 && (
                        <div className="border-t border-slate-200 pt-4 space-y-2">
                            <h3 className="text-sm font-semibold text-slate-800">{portalStrings.erp.movementsTitle}</h3>
                            <ul className="space-y-3">
                                {publications.map((pub) => (
                                    <PublicationPortalRowItem key={pub.id} caseId={caseId} pub={pub} />
                                ))}
                            </ul>
                        </div>
                    )}

                    {requirements.length > 0 && (
                        <div className="border-t border-slate-200 pt-4 space-y-2">
                            <h3 className="text-sm font-semibold text-slate-800">
                                Solicitações de documentos no Portal
                            </h3>
                            <ul className="space-y-3">
                                {requirements.map((req) => (
                                    <RequirementPortalRowItem key={req.id} caseId={caseId} req={req} />
                                ))}
                            </ul>
                        </div>
                    )}
                </>
            )}
        </section>
    );
}

function PublicationPortalRowItem({ caseId, pub }: { caseId: number; pub: PortalPublicationRow }) {
    const [visible, setVisible] = useState(pub.portal_visible);
    const [summary, setSummary] = useState(pub.portal_summary ?? '');
    const [saving, setSaving] = useState(false);

    const save = (e: FormEvent) => {
        e.preventDefault();
        setSaving(true);
        router.put(
            `/erp/juridico/cases/${caseId}/publicacoes/${pub.id}/portal`,
            { portal_visible: visible, portal_summary: summary },
            {
                preserveScroll: true,
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <li className="rounded-md border border-slate-200 p-3 text-xs space-y-2">
            <div className="font-medium text-slate-800">
                {formatIsoDateBR(pub.availability_date)}
                {pub.document_type ? ` · ${pub.document_type}` : ''}
            </div>
            <form onSubmit={save} className="space-y-2">
                <label className="flex items-center gap-2 text-slate-700">
                    <input type="checkbox" checked={visible} onChange={(e) => setVisible(e.target.checked)} />
                    {portalStrings.erp.showInPortal}
                </label>
                <textarea
                    rows={2}
                    maxLength={2000}
                    value={summary}
                    onChange={(e) => setSummary(e.target.value)}
                    placeholder={portalStrings.erp.movementSummaryPlaceholder}
                    className="block w-full rounded-md border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900"
                />
                <button
                    type="submit"
                    disabled={saving}
                    className="rounded-md border border-slate-300 bg-white px-2.5 py-1 font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-60"
                >
                    {portalStrings.erp.saveMovement}
                </button>
            </form>
        </li>
    );
}

function RequirementPortalRowItem({ caseId, req }: { caseId: number; req: PortalRequirementRow }) {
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
            {
                preserveScroll: true,
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <li className="rounded-md border border-slate-200 p-3 text-xs space-y-2">
            <div className="font-medium text-slate-800">{req.label}</div>
            <form onSubmit={save} className="space-y-2">
                <label className="flex items-center gap-2 text-slate-700">
                    <input type="checkbox" checked={requested} onChange={(e) => setRequested(e.target.checked)} />
                    {portalStrings.erp.requestFromClient}
                </label>
                <input
                    type="text"
                    maxLength={1000}
                    value={instruction}
                    onChange={(e) => setInstruction(e.target.value)}
                    placeholder={portalStrings.erp.instructionPlaceholder}
                    className="block w-full rounded-md border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900"
                />
                <div className="flex flex-wrap gap-2">
                    <input
                        type="date"
                        aria-label={portalStrings.erp.dueOnLabel}
                        value={dueOn}
                        onChange={(e) => setDueOn(e.target.value)}
                        className="rounded-md border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900"
                    />
                    <input
                        type="text"
                        maxLength={1000}
                        value={clientMessage}
                        onChange={(e) => setClientMessage(e.target.value)}
                        placeholder={portalStrings.erp.clientMessagePlaceholder}
                        className="min-w-[240px] flex-1 rounded-md border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900"
                    />
                </div>
                <button
                    type="submit"
                    disabled={saving}
                    className="rounded-md border border-slate-300 bg-white px-2.5 py-1 font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-60"
                >
                    {portalStrings.erp.saveRequest}
                </button>
            </form>
        </li>
    );
}
