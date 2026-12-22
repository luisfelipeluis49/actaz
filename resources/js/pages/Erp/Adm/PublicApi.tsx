import { Head, usePage } from '@inertiajs/react';

import { Notice } from '../../../components/adm/AdmUi';
import { DeliveriesTable } from '../../../components/adm/public-api/DeliveriesTable';
import { McpSection } from '../../../components/adm/public-api/McpSection';
import { SecretReveal } from '../../../components/adm/public-api/SecretReveal';
import { TokenCreateForm } from '../../../components/adm/public-api/TokenCreateForm';
import { TokensTable } from '../../../components/adm/public-api/TokensTable';
import type { PublicApiProps } from '../../../components/adm/public-api/types';
import { WebhookCreateForm } from '../../../components/adm/public-api/WebhookCreateForm';
import { WebhooksList } from '../../../components/adm/public-api/WebhooksList';
import { Section } from '../../../components/ui';
import { publicApiText } from '../../../i18n/publicApi';
import ErpLayout from '../../../layouts/ErpLayout';

const t = publicApiText;

/** Flash `status` shared by HandleInertiaRequests, plus page-level errors (e.g. rotating a revoked token). */
function FlashMessages() {
    const { status, errors } = usePage<{
        status?: string | null;
        errors?: Record<string, string>;
    }>().props;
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
        <div data-section="tokens">
            <Section id="pat-title" variant="plain" title={t.tokens.title} description={t.tokens.description}>
                <div className="space-y-4">
                    <TokenCreateForm scopes={props.available_scopes} />
                    <TokensTable tokens={props.tokens} showOwner={props.can_manage_webhooks} />
                </div>
            </Section>
        </div>
    );
}

function WebhooksSection({ props }: { props: PublicApiProps }) {
    return (
        <div data-section="webhooks">
            <Section id="webhooks-title" variant="plain" title={t.webhooks.title} description={t.webhooks.description}>
                <div className="space-y-4">
                    <WebhookCreateForm events={props.available_events} />
                    <WebhooksList webhooks={props.webhooks} events={props.available_events} />
                    <div data-section="deliveries">
                        <Section as="h3" variant="plain" title={t.deliveries.title}>
                            <DeliveriesTable deliveries={props.recent_deliveries} webhooks={props.webhooks} />
                        </Section>
                    </div>
                </div>
            </Section>
        </div>
    );
}

/** /adm/api (#221): personal access tokens and MCP status for every active member; outbound webhooks for administrators. */
export default function PublicApi(props: PublicApiProps) {
    return (
        <ErpLayout title={t.pageTitle} description={t.intro}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <div className="space-y-8">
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
                <McpSection mcp={props.mcp} />
                {props.can_manage_webhooks && <WebhooksSection props={props} />}
            </div>
        </ErpLayout>
    );
}
