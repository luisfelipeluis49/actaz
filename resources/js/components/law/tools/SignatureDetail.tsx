import { router } from '@inertiajs/react';

import { codeWords, signatureEventWords } from '../../../i18n/codes';
import { shortDigest, signatureStatusLabel, signaturesPtBR as t } from '../../../i18n/signatures';
import { Button, Card } from '../../ui';
import { type EventRow, type RequestRow, SIGNATURES_PAGE as PAGE } from './signature-types';
import { SignatureSendForm } from './SignatureForms';

function DetailFacts({ detail }: { detail: RequestRow }) {
    return (
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2">
            <dt className="text-foreground-muted">{t.detail.version}</dt>
            <dd className="tabular-nums">{detail.vault_version_number}</dd>
            <dt className="text-foreground-muted">{t.detail.digest}</dt>
            <dd className="font-mono text-xs break-all" title={detail.document_sha256}>
                {shortDigest(detail.document_sha256)}
            </dd>
            {detail.provider && (
                <>
                    <dt className="text-foreground-muted">{t.detail.sentVia}</dt>
                    <dd>{detail.provider}</dd>
                </>
            )}
            {detail.signed_sha256 && (
                <>
                    <dt className="text-foreground-muted">{t.detail.signedHash}</dt>
                    <dd className="font-mono text-xs break-all">{shortDigest(detail.signed_sha256)}</dd>
                </>
            )}
        </dl>
    );
}

function Signers({ detail }: { detail: RequestRow }) {
    return (
        <div>
            <h3 className="mb-1 font-semibold text-foreground">{t.detail.signers}</h3>
            <ul className="space-y-1">
                {detail.signers.map((signer) => (
                    <li key={signer.position} className="flex flex-wrap justify-between gap-2">
                        <span>
                            {signer.name} <span className="text-foreground-muted">({signer.email})</span>
                        </span>
                        <span className="text-foreground-muted">{signatureStatusLabel(signer.status)}</span>
                    </li>
                ))}
            </ul>
        </div>
    );
}

function DetailActions({ detail }: { detail: RequestRow }) {
    const consult = () => router.post(`${PAGE}/${detail.id}/consultar`, {}, { preserveScroll: true });
    const cancel = () =>
        router.post(
            `${PAGE}/${detail.id}/cancelamento`,
            { revision: String(detail.revision) },
            { preserveScroll: true },
        );
    return (
        <div className="flex flex-wrap gap-2">
            {detail.can_consult && (
                <Button variant="secondary" onClick={consult}>
                    {t.consult}
                </Button>
            )}
            {detail.can_cancel && (
                <Button variant="secondary" onClick={cancel}>
                    {t.cancel.submit}
                </Button>
            )}
        </div>
    );
}

function EventLog({ events }: { events: EventRow[] }) {
    return (
        <div>
            <h3 className="mb-1 font-semibold text-foreground">{t.detail.events}</h3>
            {events.length === 0 ? (
                <p className="text-foreground-muted">{t.detail.noEvents}</p>
            ) : (
                <ol className="space-y-1">
                    {events.map((event, index) => (
                        <li key={index}>
                            <span className="text-foreground-muted tabular-nums">{event.created_at}</span> ·{' '}
                            {codeWords(signatureEventWords, event.action, 'Outro evento')}
                            {event.actor ? ` · ${event.actor}` : ''}
                        </li>
                    ))}
                </ol>
            )}
        </div>
    );
}

export function SignatureDetail({ detail, events }: { detail: RequestRow | null; events: EventRow[] }) {
    return (
        <Card as="section" aria-labelledby="signature-detail-title">
            <h2
                id="signature-detail-title"
                className="border-b border-border px-4 py-3 text-base font-semibold text-foreground"
            >
                {detail ? (detail.document_title ?? t.detail.document) : t.detail.signers}
            </h2>
            {!detail ? (
                <p className="px-4 py-6 text-sm text-foreground-muted">{t.empty}</p>
            ) : (
                <div className="space-y-5 px-4 py-4 text-sm text-foreground">
                    <DetailFacts detail={detail} />
                    {detail.signers.length > 0 && <Signers detail={detail} />}
                    {detail.can_send && <SignatureSendForm request={detail} />}
                    <DetailActions detail={detail} />
                    <EventLog events={events} />
                </div>
            )}
        </Card>
    );
}
