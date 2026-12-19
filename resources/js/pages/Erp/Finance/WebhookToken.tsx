import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';
import { Notice } from '../../../components/finance/part-b/Notice';
import { Button, buttonClasses, Card } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';
import { paymentChargeText as t } from '../../../i18n/finance';

type Props = { firm: { name: string }; token: string; webhook_url: string };

const codeClass = 'rounded-control border border-border bg-surface-subtle p-3 font-mono font-normal break-all';

function CopyButton({ token }: { token: string }) {
    const [copied, setCopied] = useState(false);
    async function copy() {
        if (!navigator.clipboard) return;
        await navigator.clipboard.writeText(token);
        setCopied(true);
    }
    return (
        <>
            <Button variant="secondary" size="lg" onClick={copy}>
                {copied ? t.copied : t.copyToken}
            </Button>
            <span aria-live="polite" className="sr-only">
                {copied ? t.copied : ''}
            </span>
        </>
    );
}

export default function WebhookToken({ firm, token, webhook_url }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={t.tokenTitle} compact>
            <Head title={`${t.tokenTitle} · ActaZ`} />
            <main className="mx-auto grid max-w-3xl gap-4 p-4">
                <Card as="section" aria-labelledby="webhook-token-title" className="grid gap-3 p-5">
                    <h1 id="webhook-token-title" className="font-serif text-2xl text-foreground">
                        {t.tokenTitle}
                    </h1>
                    <Notice tone="warning">{t.tokenNotice}</Notice>
                    <label className="grid gap-1 text-sm font-medium text-foreground">
                        {t.notificationUrl}
                        <code className={codeClass}>{webhook_url}</code>
                    </label>
                    <label className="grid gap-1 text-sm font-medium text-foreground">
                        {t.token}
                        <code className={codeClass}>{token}</code>
                    </label>
                    <CopyButton token={token} />
                    <p className="text-sm text-foreground-muted">{t.tokenOneTime}</p>
                    <Link className={buttonClasses('secondary', 'lg')} href="/erp/financeiro/cobrancas">
                        {t.backToCharges}
                    </Link>
                </Card>
            </main>
        </ErpLayout>
    );
}
