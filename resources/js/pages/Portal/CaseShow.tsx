import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { formatIsoDateBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface PortalCaseSummary {
    id: number;
    title: string;
    case_number: string | null;
    status_label: string;
    court: string | null;
    portal_status_summary: string | null;
}

interface MovementView {
    id: number;
    availability_date: string;
    summary: string;
}

interface DeadlineView {
    id: number;
    title: string;
    kind_label: string;
    soft_deadline: string;
    fatal_deadline: string;
    status_label: string;
}

interface DocumentRequestView {
    id: number;
    label: string;
    expected_kind_label: string;
    instruction: string | null;
    due_on: string | null;
    status_label: string;
    client_message: string | null;
    can_upload: boolean;
}

interface Props {
    firm: { name: string };
    contact_name: string;
    legal_case: PortalCaseSummary;
    movements: MovementView[];
    deadlines: DeadlineView[];
    document_requests: DocumentRequestView[];
}

function DocumentRequestCard({ req }: { req: DocumentRequestView }) {
    const form = useForm<{ file: File | null }>({ file: null });

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post(`/portal/solicitacoes/${req.id}/upload`, {
            forceFormData: true,
            preserveScroll: true,
            onSuccess: () => form.reset(),
        });
    };

    return (
        <li className="rounded-lg border border-slate-200 p-4">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                    <h3 className="text-sm font-semibold text-slate-900">{req.label}</h3>
                    <p className="text-xs text-slate-600">{req.expected_kind_label}</p>
                </div>
                <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-800">
                    {req.status_label}
                </span>
            </div>

            {req.instruction && <p className="mt-2 text-sm text-slate-700">{req.instruction}</p>}
            {req.due_on && (
                <p className="mt-1 text-xs text-slate-600">
                    {portalStrings.cases.dueOn}: {formatIsoDateBR(req.due_on)}
                </p>
            )}
            {req.client_message && (
                <p className="mt-2 rounded-md border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
                    {req.client_message}
                </p>
            )}

            {req.can_upload && (
                <form onSubmit={submit} className="mt-4 space-y-2 border-t border-slate-100 pt-3">
                    <label htmlFor={`portal-upload-${req.id}`} className="block text-xs font-medium text-slate-700">
                        {portalStrings.cases.uploadLabel}
                    </label>
                    <div className="flex flex-wrap items-center gap-3">
                        <input
                            id={`portal-upload-${req.id}`}
                            type="file"
                            accept=".pdf,.jpg,.jpeg,.png,application/pdf,image/jpeg,image/png"
                            onChange={(e) => form.setData('file', e.target.files?.[0] ?? null)}
                            className="block text-xs text-slate-700 file:mr-3 file:rounded-md file:border file:border-slate-300 file:bg-white file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-slate-800 hover:file:bg-slate-50"
                        />
                        <button
                            type="submit"
                            disabled={form.processing || !form.data.file}
                            className="rounded-md bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:opacity-60"
                        >
                            {form.processing ? portalStrings.cases.uploadSubmitting : portalStrings.cases.uploadSubmit}
                        </button>
                    </div>
                    {form.errors.file && (
                        <p className="text-xs text-red-700" role="alert">
                            {form.errors.file}
                        </p>
                    )}
                </form>
            )}
        </li>
    );
}

export default function PortalCaseShow({
    firm,
    contact_name,
    legal_case,
    movements,
    deadlines,
    document_requests,
}: Props) {
    return (
        <PortalLayout title={legal_case.title} firmName={firm.name} authenticated contactName={contact_name}>
            <div className="space-y-6">
                <div>
                    <Link href="/portal" className="text-sm font-medium text-slate-700 underline hover:text-slate-900">
                        ← {portalStrings.cases.backToCases}
                    </Link>
                    <h1 className="mt-2 text-2xl font-semibold text-slate-900">{legal_case.title}</h1>
                    <div className="mt-1 flex flex-wrap gap-x-4 gap-y-1 text-sm text-slate-600">
                        {legal_case.case_number && (
                            <span>
                                {portalStrings.cases.caseNumberLabel}:{' '}
                                <strong className="font-mono">{legal_case.case_number}</strong>
                            </span>
                        )}
                        {legal_case.court && (
                            <span>
                                {portalStrings.cases.courtLabel}: {legal_case.court}
                            </span>
                        )}
                        <span>
                            {portalStrings.cases.statusLabel}: <strong>{legal_case.status_label}</strong>
                        </span>
                    </div>
                </div>

                {legal_case.portal_status_summary && (
                    <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                        <h2 className="text-base font-semibold text-slate-900">{portalStrings.cases.summaryHeading}</h2>
                        <p className="mt-2 text-sm text-slate-700">{legal_case.portal_status_summary}</p>
                    </section>
                )}

                <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <h2 className="text-base font-semibold text-slate-900">{portalStrings.cases.requestsHeading}</h2>
                    {document_requests.length === 0 ? (
                        <p className="mt-2 text-sm text-slate-600">{portalStrings.cases.requestsEmpty}</p>
                    ) : (
                        <ul className="mt-3 space-y-3">
                            {document_requests.map((req) => (
                                <DocumentRequestCard key={req.id} req={req} />
                            ))}
                        </ul>
                    )}
                </section>

                <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <h2 className="text-base font-semibold text-slate-900">{portalStrings.cases.deadlinesHeading}</h2>
                    {deadlines.length === 0 ? (
                        <p className="mt-2 text-sm text-slate-600">{portalStrings.cases.deadlinesEmpty}</p>
                    ) : (
                        <ul className="mt-3 divide-y divide-slate-100">
                            {deadlines.map((d) => (
                                <li
                                    key={d.id}
                                    className="flex flex-wrap items-center justify-between gap-2 py-2.5 text-sm"
                                >
                                    <div>
                                        <p className="font-medium text-slate-900">{d.title}</p>
                                        <p className="text-xs text-slate-600">{d.kind_label}</p>
                                    </div>
                                    <div className="text-right text-xs text-slate-700">
                                        <p>
                                            {portalStrings.cases.fatalDeadline}:{' '}
                                            <strong>{formatIsoDateBR(d.fatal_deadline)}</strong>
                                        </p>
                                        <p className="text-slate-500">{d.status_label}</p>
                                    </div>
                                </li>
                            ))}
                        </ul>
                    )}
                </section>

                <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <h2 className="text-base font-semibold text-slate-900">{portalStrings.cases.movementsHeading}</h2>
                    {movements.length === 0 ? (
                        <p className="mt-2 text-sm text-slate-600">{portalStrings.cases.movementsEmpty}</p>
                    ) : (
                        <ul className="mt-3 space-y-3">
                            {movements.map((m) => (
                                <li key={m.id} className="rounded-lg bg-slate-50 p-3 text-sm">
                                    <p className="text-xs font-medium text-slate-500">
                                        {formatIsoDateBR(m.availability_date)}
                                    </p>
                                    <p className="mt-1 text-slate-800">{m.summary}</p>
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
            </div>
        </PortalLayout>
    );
}
