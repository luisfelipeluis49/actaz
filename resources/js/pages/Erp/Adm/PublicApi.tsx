import { Head, usePage } from '@inertiajs/react';

import { Notice, sectionTitle } from '../../../components/adm/AdmUi';
import { DeliveriesTable } from '../../../components/adm/public-api/DeliveriesTable';
import { SecretReveal } from '../../../components/adm/public-api/SecretReveal';
import { TokenCreateForm } from '../../../components/adm/public-api/TokenCreateForm';
import { TokensTable } from '../../../components/adm/public-api/TokensTable';
import type { PublicApiProps } from '../../../components/adm/public-api/types';
import { WebhookCreateForm } from '../../../components/adm/public-api/WebhookCreateForm';
import { WebhooksList } from '../../../components/adm/public-api/WebhooksList';
import { publicApiText } from '../../../i18n/publicApi';
import ErpLayout from '../../../layouts/ErpLayout';

const t = publicApiText;

/** Flash `status` shared by HandleInertiaRequests, plus page-level errors (e.g. rotating a revoked token). */
function FlashMessages() {
    const { status, errors } = usePage<{ status?: string | null; errors?: Record<string, string> }>().props;
    const pageError = errors?.token ?? errors?.webhook ?? errors?.delivery ?? errors?.error ?? errors?.message;
    return (
        <>
            {typeof status === 'string' && status !== '' && (
                <Notice tone="success" role="status">
                    {status}
                </Notice>
            )}
            {pageError && (
                <Notice tone="danger" role="alert">
                    {pageError}
                </Notice>
            )}
        </>
    );
}

function TokensSection({ props }: { props: PublicApiProps }) {
    return (
        <section aria-labelledby="pat-title" className="space-y-4" data-section="tokens">
            <div>
                <h2 id="pat-title" className={sectionTitle}>
                    {t.tokens.title}
                </h2>
                <p className="text-sm text-foreground-muted">{t.tokens.description}</p>
            </div>
            <TokenCreateForm scopes={props.available_scopes} />
            <TokensTable tokens={props.tokens} showOwner={props.can_manage_webhooks} />
        </section>
    );
}

function WebhooksSection({ props }: { props: PublicApiProps }) {
    return (
        <section aria-labelledby="webhooks-title" className="space-y-4" data-section="webhooks">
            <div>
                <h2 id="webhooks-title" className={sectionTitle}>
                    {t.webhooks.title}
                </h2>
                <p className="text-sm text-foreground-muted">{t.webhooks.description}</p>
            </div>
            <WebhookCreateForm events={props.available_events} />
            <WebhooksList webhooks={props.webhooks} events={props.available_events} />
            <div className="space-y-3" data-section="deliveries">
                <h3 className="font-serif text-lg text-foreground">{t.deliveries.title}</h3>
                <DeliveriesTable deliveries={props.recent_deliveries} webhooks={props.webhooks} />
            </div>
        </section>
    );
}

/** /adm/api (#221): personal access tokens for every active member; outbound webhooks for administrators. */
export default function PublicApi(props: PublicApiProps) {
    return (
        <ErpLayout title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <div className="space-y-8">
                <p className="text-sm text-foreground-muted">{t.intro}</p>
                <FlashMessages />
                <SecretReveal
                    key={`token-${props.revealed_token ?? 'none'}`}
                    kind="token"
                    secret={props.revealed_token}
                    title={t.reveal.tokenTitle}
                    label={t.reveal.tokenLabel}
                />
                <SecretReveal
                    key={`webhook-${props.revealed_webhook_secret ?? 'none'}`}
                    kind="webhook"
                    secret={props.revealed_webhook_secret}
                    title={t.reveal.webhookTitle}
                    label={t.reveal.webhookLabel}
                />
                <TokensSection props={props} />
                {props.can_manage_webhooks && <WebhooksSection props={props} />}
            </div>
        </ErpLayout>
    );
}
