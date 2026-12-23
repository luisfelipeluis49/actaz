import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Badge, type BadgeTone, Button, buttonClasses, FormField, Input, Select } from '../../ui';
import { type Invoice, money, type NfseDocumentSummary, type NfsePreview } from './invoicing-types';

const t = text.nfse;

const nfseTone: Record<string, BadgeTone> = {
    preparada: 'neutral',
    enviando: 'warning',
    autorizada: 'success',
    rejeitada: 'danger',
    incerta: 'warning',
    nao_localizada: 'warning',
    cancelando: 'warning',
    cancelada: 'neutral',
    validada_teste: 'neutral',
};

function TakerDocumentInlineForm({ invoiceId, onSaved }: { invoiceId: number; onSaved: () => void }) {
    const form = useForm({ document_kind: 'cnpj', document: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/tomador-documento`, {
            preserveScroll: true,
            preserveState: 'errors',
            onSuccess: onSaved,
        });
    }
    return (
        <form className="grid gap-2 rounded-control border border-border p-3" onSubmit={submit}>
            <p className="text-xs font-semibold text-foreground">{t.takerDocTitle}</p>
            <FormField label={t.takerDocKind} error={form.errors.document_kind}>
                <Select value={form.data.document_kind} onChange={(e) => form.setData('document_kind', e.target.value)}>
                    <option value="cnpj">CNPJ</option>
                    <option value="cpf">CPF</option>
                </Select>
            </FormField>
            <FormField label={t.takerDocValue} error={form.errors.document}>
                <Input required value={form.data.document} onChange={(e) => form.setData('document', e.target.value)} />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.saveTakerDoc}
            </Button>
        </form>
    );
}

function PreviewMetadataRows({ preview }: { preview: NfsePreview }) {
    const serviceCode = preview.national_service_code ?? preview.municipal_service_code ?? '—';
    return (
        <>
            <dt>Provedor</dt>
            <dd className="text-right font-medium">{preview.provider_label ?? 'Não resolvido'}</dd>
            <dt>Ambiente</dt>
            <dd className="text-right font-medium">
                {preview.environment === 'homologacao' ? 'Homologação (SEM VALOR FISCAL)' : 'Produção'}
            </dd>
            <dt>Prestador (CNPJ)</dt>
            <dd className="text-right">{preview.issuer_cnpj ?? '—'}</dd>
            <dt>Município (IBGE)</dt>
            <dd className="text-right">{preview.municipality_ibge ?? '—'}</dd>
            <dt>Regime</dt>
            <dd className="text-right">{preview.tax_regime_label}</dd>
            <dt>Código do serviço</dt>
            <dd className="text-right">{serviceCode}</dd>
            <dt>Tomador</dt>
            <dd className="text-right">
                {preview.taker_name} ({preview.taker_document_masked ?? 'sem documento'})
            </dd>
        </>
    );
}

function PreviewAmountRows({ preview }: { preview: NfsePreview }) {
    return (
        <>
            <dt>Honorários (base NFS-e)</dt>
            <dd className="text-right">{money(preview.service_gross_cents)}</dd>
            <dt>Reembolsos (fora da NFS-e)</dt>
            <dd className="text-right">{money(preview.expense_excluded_cents)}</dd>
            <dt>ISS retido</dt>
            <dd className="text-right">{money(preview.iss_cents)}</dd>
            <dt>IRRF / CSRF</dt>
            <dd className="text-right">
                {money(preview.irrf_cents)} / {money(preview.csrf_cents)}
            </dd>
            <dt className="font-semibold">Líquido</dt>
            <dd className="text-right font-semibold">{money(preview.net_cents)}</dd>
        </>
    );
}

function PreviewDetails({ preview }: { preview: NfsePreview }) {
    return (
        <dl className="grid grid-cols-2 gap-x-3 gap-y-1 text-xs tabular-nums">
            <PreviewMetadataRows preview={preview} />
            <PreviewAmountRows preview={preview} />
        </dl>
    );
}

type PreviewBodyProps = {
    invoiceId: number;
    preview: NfsePreview;
    issuing: boolean;
    onClose: () => void;
    onReload: () => void;
    onConfirm: () => void;
};

function resolvePreviewButtonLabel(preview: NfsePreview, issuing: boolean, isValidateOnly: boolean) {
    if (issuing) return t.issuing;
    if (isValidateOnly) return t.confirmValidateOnly;
    return preview.is_same_id_resend ? t.confirmResend : t.confirmIssue;
}

function PreviewBody({ invoiceId, preview, issuing, onClose, onReload, onConfirm }: PreviewBodyProps) {
    const isValidateOnly = preview.environment === 'homologacao' && preview.test_mode_capability === 'validate_only';
    const buttonLabel = resolvePreviewButtonLabel(preview, issuing, isValidateOnly);
    return (
        <section className="grid gap-3 rounded-control border border-border bg-surface-subtle p-3 text-sm">
            <div className="flex items-center justify-between gap-2">
                <h4 className="font-semibold text-foreground">{t.previewTitle}</h4>
                <Button type="button" variant="ghost" onClick={onClose}>
                    {t.hidePreview}
                </Button>
            </div>
            <p className="text-xs text-foreground-muted">{t.previewNotice}</p>
            {preview.environment === 'homologacao' && (
                <p className="text-xs font-semibold text-warning-emphasis">{t.homologacaoBanner}</p>
            )}
            {isValidateOnly && <p className="text-xs font-medium text-warning-emphasis">{t.validateOnlyNotice}</p>}
            {preview.is_same_id_resend && <p className="text-xs font-medium text-foreground">{t.sameIdResendNotice}</p>}
            <PreviewDetails preview={preview} />
            {!preview.taker_document_masked && <TakerDocumentInlineForm invoiceId={invoiceId} onSaved={onReload} />}
            {preview.blocking_issues.length > 0 && (
                <ul role="alert" className="list-disc pl-4 text-xs text-danger-emphasis">
                    {preview.blocking_issues.map((issue) => (
                        <li key={issue}>{issue}</li>
                    ))}
                </ul>
            )}
            <Button type="button" disabled={!preview.can_issue || issuing} onClick={onConfirm}>
                {buttonLabel}
            </Button>
        </section>
    );
}

function buildEmitPayload(preview: NfsePreview) {
    return {
        environment: preview.environment,
        settings_revision: preview.settings_revision,
        service_gross_cents: preview.service_gross_cents,
        iss_cents: preview.iss_cents,
        irrf_cents: preview.irrf_cents,
        csrf_cents: preview.csrf_cents,
        taker_digest: preview.taker_digest,
    };
}

async function fetchNfsePreview(invoiceId: number): Promise<{ preview: NfsePreview | null; error: string | null }> {
    try {
        const resp = await fetch(`/erp/financeiro/faturamento/${invoiceId}/nfse/previa`, {
            headers: { Accept: 'application/json' },
            credentials: 'same-origin',
        });
        if (!resp.ok) {
            return { preview: null, error: `${t.previewLoadError} (HTTP ${resp.status})` };
        }
        return { preview: (await resp.json()) as NfsePreview, error: null };
    } catch {
        return { preview: null, error: t.previewLoadError };
    }
}

function useNfsePreview(invoiceId: number) {
    const [preview, setPreview] = useState<NfsePreview | null>(null);
    const [previewError, setPreviewError] = useState<string | null>(null);
    const [loading, setLoading] = useState(false);
    const [issuing, setIssuing] = useState(false);

    async function loadPreview() {
        setLoading(true);
        const result = await fetchNfsePreview(invoiceId);
        setPreview(result.preview);
        setPreviewError(result.error);
        setLoading(false);
    }

    function confirmEmit() {
        if (!preview) {
            return;
        }
        router.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/emissao`, buildEmitPayload(preview), {
            preserveScroll: true,
            preserveState: 'errors',
            onStart: () => setIssuing(true),
            onSuccess: () => setPreview(null),
            onError: () => void loadPreview(),
            onFinish: () => setIssuing(false),
        });
    }

    return { preview, setPreview, previewError, loading, issuing, loadPreview, confirmEmit };
}

function PreviewSection({ invoiceId }: { invoiceId: number }) {
    const { preview, setPreview, previewError, loading, issuing, loadPreview, confirmEmit } = useNfsePreview(invoiceId);
    if (!preview) {
        return (
            <div className="grid gap-1">
                <Button type="button" variant="secondary" disabled={loading} onClick={() => void loadPreview()}>
                    {t.previewButton}
                </Button>
                {previewError && (
                    <p role="alert" className="text-xs text-danger-emphasis">
                        {previewError}
                    </p>
                )}
            </div>
        );
    }
    return (
        <PreviewBody
            invoiceId={invoiceId}
            preview={preview}
            issuing={issuing}
            onClose={() => setPreview(null)}
            onReload={() => void loadPreview()}
            onConfirm={confirmEmit}
        />
    );
}

function CancelNfseForm({ invoiceId }: { invoiceId: number }) {
    const form = useForm({ reason_code: '1', reason_text: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/cancelamento`, {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <details className="rounded-control border border-border p-3 text-sm">
            <summary className="cursor-pointer font-medium text-danger-emphasis">{t.cancelTitle}</summary>
            <p className="mt-2 text-xs text-foreground-muted">{t.cancelExplain}</p>
            <form className="mt-3 grid gap-2" onSubmit={submit}>
                <FormField label={t.cancelReasonCode} error={form.errors.reason_code}>
                    <Select value={form.data.reason_code} onChange={(e) => form.setData('reason_code', e.target.value)}>
                        <option value="1">{t.cancelReason1}</option>
                        <option value="2">{t.cancelReason2}</option>
                        <option value="9">{t.cancelReason9}</option>
                    </Select>
                </FormField>
                <FormField label={t.cancelReasonText} error={form.errors.reason_text}>
                    <Input
                        required
                        minLength={15}
                        maxLength={255}
                        value={form.data.reason_text}
                        onChange={(e) => form.setData('reason_text', e.target.value)}
                    />
                </FormField>
                <Button type="submit" variant="danger" disabled={form.processing}>
                    {t.cancelSubmit}
                </Button>
            </form>
        </details>
    );
}

function QueryAuthorityBox({
    invoiceId,
    title,
    explain,
    detail,
}: {
    invoiceId: number;
    title: string;
    explain: string;
    detail?: string | null;
}) {
    const [checking, setChecking] = useState(false);
    function queryResult() {
        router.post(
            `/erp/financeiro/faturamento/${invoiceId}/nfse/consulta`,
            {},
            {
                preserveScroll: true,
                preserveState: 'errors',
                onStart: () => setChecking(true),
                onFinish: () => setChecking(false),
            },
        );
    }
    return (
        <div role="alert" className="grid gap-2 rounded-control border border-border bg-surface-subtle p-3 text-xs">
            <p className="font-semibold text-warning-emphasis">{title}</p>
            <p className="text-foreground-muted">{detail || explain}</p>
            <Button type="button" variant="secondary" disabled={checking} onClick={queryResult}>
                {t.queryButton}
            </Button>
        </div>
    );
}

function RejectionAndTestAlerts({ doc }: { doc: NfseDocumentSummary }) {
    return (
        <>
            {doc.status === 'nao_localizada' && (
                <div role="alert" className="rounded-control border border-border bg-surface-subtle p-2 text-xs">
                    <p className="font-semibold text-warning-emphasis">{t.notFoundTitle}</p>
                    <p className="mt-1 text-foreground-muted">{t.notFoundExplain}</p>
                </div>
            )}
            {doc.status === 'validada_teste' && (
                <div role="status" className="rounded-control border border-border bg-surface-subtle p-2 text-xs">
                    <p className="font-semibold text-foreground">{t.validatedOnlyTitle}</p>
                    {doc.rejection_message && <p className="mt-1 text-foreground-muted">{doc.rejection_message}</p>}
                </div>
            )}
            {doc.status === 'rejeitada' && (
                <div role="alert" className="rounded-control border border-border p-2 text-xs text-danger-emphasis">
                    <p className="font-semibold">
                        {doc.rejection_code}: {doc.rejection_message}
                    </p>
                    {doc.rejection_guidance && (
                        <p className="mt-1 text-foreground-muted">
                            <strong>{t.rejectionFix}:</strong> {doc.rejection_guidance}
                        </p>
                    )}
                </div>
            )}
        </>
    );
}

function StatusAlerts({
    doc,
    invoiceId,
    canManage,
}: {
    doc: NfseDocumentSummary;
    invoiceId: number;
    canManage: boolean;
}) {
    return (
        <>
            {doc.status === 'incerta' && canManage && (
                <QueryAuthorityBox
                    invoiceId={invoiceId}
                    title={t.uncertainTitle}
                    explain={t.uncertainExplain}
                    detail={doc.rejection_message}
                />
            )}
            {doc.status === 'cancelando' && canManage && (
                <QueryAuthorityBox
                    invoiceId={invoiceId}
                    title={t.cancelPendingTitle}
                    explain={t.cancelPendingExplain}
                />
            )}
            <RejectionAndTestAlerts doc={doc} />
        </>
    );
}

function NfseDownloadLinks({ invoiceId, doc }: { invoiceId: number; doc: NfseDocumentSummary }) {
    if (!['autorizada', 'cancelada', 'cancelando'].includes(doc.status)) {
        return null;
    }
    return (
        <div className="flex flex-wrap gap-2">
            <a
                className={buttonClasses('secondary')}
                href={`/erp/financeiro/faturamento/${invoiceId}/nfse/danfse`}
                target="_blank"
                rel="noreferrer"
            >
                {t.openDanfse}
            </a>
            {doc.has_authorized_xml && (
                <a className={buttonClasses('secondary')} href={`/erp/financeiro/faturamento/${invoiceId}/nfse/xml`}>
                    {t.downloadAuthorizedXml}
                </a>
            )}
        </div>
    );
}

export function NfseInvoicePanel({
    invoice,
    doc,
    nfseEnabled,
    nfseEnvironment,
    canManage,
}: {
    invoice: Invoice;
    doc: NfseDocumentSummary | undefined;
    nfseEnabled: boolean;
    nfseEnvironment: 'homologacao' | 'producao';
    canManage: boolean;
}) {
    const blockedInTargetEnv = Boolean(
        doc &&
        doc.environment === nfseEnvironment &&
        ['preparada', 'enviando', 'autorizada', 'incerta', 'cancelando'].includes(doc.status),
    );
    const canStartPreview = canManage && invoice.status === 'emitida' && nfseEnabled && !blockedInTargetEnv;

    return (
        <div className="grid gap-2">
            {doc && (
                <div className="flex flex-wrap items-center gap-2 text-xs">
                    <Badge tone={nfseTone[doc.status] ?? 'neutral'}>{t.statuses[doc.status] ?? doc.status}</Badge>
                    {doc.nfse_number && <span>nº {doc.nfse_number}</span>}
                    {doc.environment === 'homologacao' ? (
                        <Badge tone="warning">SEM VALOR FISCAL · Homologação</Badge>
                    ) : (
                        <span className="text-foreground-muted">(Produção)</span>
                    )}
                </div>
            )}
            {doc && <StatusAlerts doc={doc} invoiceId={invoice.id} canManage={canManage} />}
            {doc && <NfseDownloadLinks invoiceId={invoice.id} doc={doc} />}
            {doc?.status === 'autorizada' && canManage && <CancelNfseForm invoiceId={invoice.id} />}
            {canStartPreview && <PreviewSection invoiceId={invoice.id} />}
        </div>
    );
}
